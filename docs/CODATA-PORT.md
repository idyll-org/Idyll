# Porting codata and copatterns to boot/

*Written 2026-12-23, with Phase B of [CODATA.md](CODATA.md) built in the
Rust compiler (`compiler/`). This is the list of what boot/ needs to match
it, file by file. Nothing here is built in boot/ yet.*

The Rust change is one feature cut across every stage, so the port goes in
the same order: each stage below can be compared with the Rust compiler's
(`tests/boot.rs`) once the stages before it agree. **None of the shared
corpus (`compiler/idyllic/tests/corpus/*.txt`), TUTORIAL.md's sessions,
`lib/`, `examples/` or `bench/` uses codata yet,** so the comparisons stay
green while boot/ has none of it. The first program with `codata` added to
any of those breaks them until this port lands. The Rust tests of the
feature are `compiler/idyllic/tests/codata.rs` and
`idyll-eval/tests/codata.rs`; their programs are the ones to add to the
corpus when boot/ has caught up.

Two things change for every program, codata or not, and boot/ has to
follow them first:

- **`codata` and `cocase` are keywords**, so a program that used either as
  a name no longer parses. No program in the repository did.
- **A parse error's "expected" list can be longer**: `cocase` is one more
  way to start a term, and a projection's `.` one more way to go on after a
  name at the start of an equation. The differential dumps print every
  parse error as `(error)`, so the comparisons don't see this, but a pinned
  message does (`tests/decls.rs` pins one, now with `'cocase'`).

## Lexing and layout

**`Token.idl`, `Lex.idl`.** Two keywords, `codata` and `cocase`, as
`Token::Codata` and `Token::Cocase` (`compiler/idyllic-lexer/src/token.rs`).
`lowerKind "codata" = Codata`, `lowerKind "cocase" = Cocase`, and their
`show`. Destructors are upper case, and need nothing new: `e.D` is `Period`
then `Upper`, and `T.D` is one `QualUpper` token.

**`Layout.idl`.** `cocase` heralds a block, as `of` and `where` do: in
`isHerald`, `Cocase` is open-ended (`herald_of` in
`compiler/idyllic-layout/src/lib.rs`). The `where` after a `codata`
declaration is already a herald.

## Syntax

**`Syntax.idl`.**

- `Term`: a new `Cocase (List CoAlt)`, with `data CoAlt = CoAlt String (List
  Pat) Rhs`: the destructor's name, the patterns of its further arguments,
  and the right-hand side (`ast::Term::Cocase`, `ast::CoAlt`).
- `Pat`: a new `Proj String`, a projection in a copattern. It appears only
  in a `Def`'s patterns, after the patterns of the arguments before it
  (`ast::Pat::Proj`).
- `Data`: a new `codata : Bool`, false for `data`, `record` and a trait.

**`Parse.idl`.**

- `atom`: a projection takes a lower-case name *or an upper-case one*
  after the `.`, and `QualUpper` after an atom splits into one projection
  per segment, so `(f x).Tail.Head` is two projections. Today it is `many
  (right (just Period) lower)`; it becomes `lower | Upper | QualUpper`
  (the `projection` parser in `compiler/idyllic-parser/src/lib.rs`).
- `atom0`, or the term parser's last choice: `cocase` then a block of
  alternatives, `D p q -> e`, in braces or laid out, possibly empty
  (`cocase { }`). The destructor is an `Upper` or a `QualUpper`; the
  patterns are `apattern`s, and the right-hand side is a `case`
  alternative's, guards included.
- `decl`: a copattern equation. Its left-hand side is either `(lhs)` or a
  bare name, then one or more `.D` each followed by parameters:
  `(f p q).D x`, `((f p).D x).E y`, `(f p).D.E y`, `name.D = e`. It
  becomes a `Def f (pats ++ [Proj D] ++ args ++ [Proj E] ++ ..) Nothing
  rhs`. It is tried after the wildcard equation and before the prefix one
  (`copattern_lhs` in the Rust parser). A bare `name` followed by `.`
  is only a copattern at the start of an equation; anywhere else `name.D`
  is a projection.

**`Items.idl`.** `dataItem` accepts `codata` as it accepts `data`:
`codata T params [: kind] where` and a destructor signature on each line,
`D : T params -> rest`. A codata type with `= C ..` constructors is an
error ("a codata type is declared by its destructors' types"). Each
destructor's first explicit `Pi` gets the grade `[0..1]` when it has none
(`observing` in the Rust parser); `(self : [g] T a) -> ..` keeps its own.

**`Dump.idl`.** `Cocase` and `Proj` in the dumps, as
`compiler/idyllic/tests/support/differential.rs` prints them: the AST's
`(cocase (D (pats) rhs) ..)` and `(pproj D)`, HIR's `(pproj D#u)`, and
Core's `(cocase (method #u "D" body) ..)` and `(proj e #u "D")`. The
`codata` flag is not dumped (so a `data` dump is unchanged).

## Names

**`Hir.idl`.** `HPat`: `Proj Id`. `HData`: `hcodata : Bool`.
`PackageNames`: `codatas : List Int`, the uniques of the codata types a
package exports (serialised with a default of none, so older packages
read). No new `HTerm`: a `cocase` is renamed to a `Match` (below).

**`Rename.idl`.**

- Binding a program: a codata type's destructors go into the table of
  record fields (`recordsWith` and friends), each under its own name, and
  the type into a set of codata types (`codatas`). Imports and exports
  carry the set (`PackageNames.codatas`).
- A projection `e.D` with `D` upper case resolves `D` as a destructor:
  `T.D` by its path, or a bare `D` as the one destructor of that name of a
  codata type in scope. A name that is neither is "no codata type in scope
  has the destructor D". (`fn destructor` in
  `compiler/idyllic-rename/src/lib.rs`.) Lower-case projections are
  records', as before.
- `recordNamed` refuses a codata type: it has no constructor to build or
  update it with.
- `cocase alts` renames to `Match [Clause [Proj D, pats..] rhs, ..]`:
  a `\`-less lambda whose clauses start with a projection. (`fn cocase`.)
- A copattern equation's `Pat.Proj D` resolves `D` as above.
- `freeVariables` (the names a `\`-less block's lambda closes over)
  does not look inside a `Cocase`, as it does not inside a `case`'s
  alternatives.

**`Scc.idl`.** `freePat`/`sccPat`: `Proj` binds and mentions nothing.
A codata type's destructors are its `HData`'s `hctors`, so ordering needs
nothing else: a definition that projects one depends on its type as one
that builds a constructor does. A definition by copatterns has clauses,
so it is a `Rec` group, as any definition by matching with a signature
is.

## Core and values

**`Core.idl`.** Two new forms, and an entry for each in every walk
(`altsSame`-style equality, show, `altsMention`, `transform`, and the
others `compiler/idyllic-typecheck/src/core.rs` extends):

- `Cocase (List CoMethod)`, `data CoMethod = CoMethod Int String Core`:
  a method for each destructor, by unique and name. The methods bind
  nothing; a destructor that takes arguments has a method body of lambdas.
  Shown `cocase { D -> e; .. }`.
- `Proj Core Int String`: a destructor applied to its value. Shown `e.D`.

**`Value.idl`.** `Elim`: `Proj Int String`. `Value`: `Cocase (List Value)
(List CoMethod)`, a `cocase` with the environment it was made in.
`atomKey` and `spineKey` give each a key.

**`Eval.idl`.**

- `vproj v d name`: on a `Cocase`, evaluate method `d`'s body in its
  environment; with no method for it, an error value; on a neutral, add
  `Proj d name` to its spine (`vproj` in
  `compiler/idyllic-typecheck/src/eval.rs`).
- `vapp`: a destructor is also a function. Applied as a constant to all
  its type's parameters and then the value, it is `vproj` of the value.
- `eval`: `Cocase ms` is `Cocase env ms`; `Proj e d n` is `vproj`.
- `applySpine` applies `Proj`; `quote` quotes a `Cocase` method by method,
  each body evaluated in its environment and quoted; `quoteSpine` quotes
  `Proj` back to `Proj`.

**`Unify.idl`.**

- `Cocase` with `Cocase`: method by method, by unique.
- **Lazy eta.** A `Cocase` with anything else: each of its methods'
  bodies with `vproj` of the other side by that destructor. This arm goes
  after the flexible ones, so a metavariable is solved with the `Cocase`
  itself and not compared by observations. Nothing is ever eta-expanded
  by its type.
- `unifySpine`: `Proj` with `Proj` of the same destructor.
- `renameSpine` and the renaming of a solution: `Proj`, and `Cocase`
  method by method.

## Checking

**`Datas.idl`/`Check.idl` (`declareDatas`).**

- A codata type goes into its own table, `codatas : Map Int (List Int)`,
  the type's destructors in declaration order, and not into `datas`.
- Its kind, when not given: `Type`, or `Type 1` when a destructor binds a
  type after the value, `Walk : Tree -> {a : Type} -> ..`
  (`quantifies_over_types` in `compiler/idyllic-typecheck/src/elab.rs`).
  This is how a constructor that binds a type makes its data type large,
  and keeps impredicativity out.
- Each destructor's signature is checked under the type's parameters
  (`declare_dtors` in `elab.rs`), each one with the destructors before it
  in scope as constants, so that `Snd : (s : Sigma a b) -> b s.Fst`
  can observe `Fst`. Then:
  - generalising its free names must add nothing before the value: a
    type variable has to be bound after it, `{b : Type}`, or it is the
    error `DtorSelf` ("D does not observe a T");
  - the first binder is explicit and its type is exactly `T params`;
  - every later piece is checked as a constructor field's is: a large
    one in a small type is `LargeField`, and the type must occur strictly
    positively in what follows the value (`Field { ty = rest }` in
    `Positivity.idl`'s `checkFields`).
  - its constant's type is `{params : [0] _} -> sig`, and a
    `DtorInfo { name, data, dataName, index, params }` is kept for it,
    `index` its place in the declaration.
- `TypeCheckResult`/`CompiledPackage`: `dtors` and `codatas`, imported,
  exported, merged and linked as `ctors` and `datas` are (`packages.rs`).
  `typeConstructors` includes codata types.

**`Elab.idl`.**

- `applyTo`: once a destructor constant has all its parameters and the
  value, the application is rewritten to `Proj e d name` (`projected` in
  `elab.rs`); with fewer it stays an application, a destructor as a
  function.
- A projection `e.D` with `D` a destructor elaborates to that application
  (the renamer gives it the destructor's unique).
- The view of a group phase 0 (#170) made, with what only a lambda whose
  own type says `! Div` does left out, also leaves out what a `cocase`'s
  method does when its destructor's type says `! Div` where the method's
  own lambdas get to (`DivPart::Methods`, noted in `result_split` in
  `matching.rs`, emptied by `without_div_parts` in `elab.rs`). A group not
  seen to end is seen again with those left out, and accepted, opaque, if
  it ends then: `(from n).Tail = from (n + 1)` at `Tail : Stream a ->
  Stream a ! Div` is accepted; the head is still a value.

**`Elab.idl`, matching (`tree`, `intro`, `split` and around them).**
Copatterns are a *result split*, the counterpart of a case split, as in
Cockx and Abel's elaboration (`result_split` in
`compiler/idyllic-typecheck/src/matching.rs`):

- `tree`: when the first pending pattern of the first problem is a `Proj`
  and the goal is not an implicit `Pi` to introduce, result-split. When
  there are no problems and the goal is a codata type with no destructors,
  the answer is the empty `cocase`.
- `intro`: a `Proj` where an explicit argument is expected is
  `MixedCopatterns` ("an argument where a destructor is observed");
  `simplify` meeting a `Proj` is `MisplacedCopattern` ("a copattern is not
  a pattern").
- `resultSplit`: force the goal (a flexible goal is unified with `T ?params`
  from the first problem's destructor). It must be a codata type
  (`NotCodata` otherwise). Group the problems by their first `Proj`, by
  unique and else by name (a name of no destructor of the type is
  `NoSuchDestructor`, once, only if the renamer resolved it). A destructor
  with no group is `MissingDestructors` ("not every destructor is
  defined", the missing ones named). For each destructor, in order: its
  type at the parameters, applied to the `cocase` built so far (so a later
  destructor's type sees the earlier methods), split into result and
  effects; every equation of the group must take as many arguments
  (`ClauseArity`); match the group's rest against that type, with the
  matcher's arguments saved and restored around it; close the method's
  effects with what its type allows. The methods' usages are **joined**,
  as a `case`'s alternatives' are, which is what makes a linear variable
  usable once in each. The result is `Runtime (Has goal) (Cocase methods)`:
  the note gives lowering its type.
- `explicitPatterns` counts patterns up to the first `Proj`;
  `mentionsIn` walks `Proj` and `Cocase`.

**`Positivity.idl`.** `Cocase` is written like any term; `Elim.Proj` is
ignored in a spine.

**`Termination.idl`.**

- `term`/`termApp`: `Proj` walks its value; `Cocase` walks each method
  body as an ordinary call site. This is still Phase B: a call under a
  destructor gets no credit for being guarded (Phase C's
  observation-depth slot goes here).
- Unfolding (`unfoldDef`, `evalTree` in `Eval.idl`): a transparent
  definition whose case tree is a result split unfolds only under a spine
  with enough arguments **and** a `Proj` of a destructor it has a method
  for, so `(nats n).Tail` unfolds and `nats n` alone stays a call
  (`eval_tree_on`, `method_on`, `tree_has_cocase` in `termination.rs`).
  A tree with no `cocase` unfolds as before.

**`Typer.idl`.**

- `ty`: `Cocase` has no type of its own (it is always under `Has`);
  `Proj e d` has the destructor's result at `e`'s type's parameters
  (`observed`).
- Effects: `Cocase` has none; `Proj` has its destructor's.
- `repByHead`: a codata type is a `Ptr`.

**Pruning and linking** (`prune.rs`'s `references`, `Link.idl`'s
`refers`/`references`, `Packages.idl`'s `uses`): walk `Proj` and `Cocase`.
Missing these is what makes a copattern definition look unused, and then
be quoted where it is lowered.

## Lowering

**`Lower.idl`** (`compiler/idyllic-cut/src/lower.rs`). A codata value is one
Cut `cocase` with a method for each destructor; a projection calls one.

- `term`, first: a destructor constant applied to fewer than its
  parameters and value is a function, `\self -> self.D`, with
  `Binds { grade = 0..1, ty = T args }` on its lambda; applied to more,
  the projection applied to the rest (`destructor_applied`).
- `Cocase ms` (also under `Has`): `Producer.Cocase` with one method per
  destructor, **in declaration order** (`DtorInfo.index`), named by the
  destructor, taking no parameters and one continuation. A method whose
  body is a lambda lowers it as a lambda (a closure is returned); a
  destructor that takes arguments is a method returning a closure, not a
  method of more parameters. A type-binding destructor's method returns a
  generic closure through the same `#genericN` scheme any lambda over a
  type uses.
- `Proj e d name`: lower `e` to an atom (with the conversions an
  application's function gets), then `Consumer.Method name [] [k]`.
- `makes`, `mentions`, `onlyPaired`, `used`: walk `Proj` and `Cocase`.

**`Cut.idl`, `CutRead.idl`, `Flow.idl`, `Copies.idl`, `Certain.idl`.**
Nothing new: they already have multi-method `cocase` and `Method`, which
lambdas use.

## The reference interpreter

`idyll-eval` is Rust only, and has `Value::Object { env, methods }`,
`Value::Dtor`, `Frame::Proj` for codata. boot/ has nothing to port there.

## Order and checks

1. Lex, layout, parse, dump (`boot_lexes_..`, `boot_parses_..`).
2. Rename, HIR, SCC (`boot_renames_..`, `boot_orders_..`).
3. Core, values, eval, unify, declaring codata, result splitting,
   termination, positivity (`boot_checks_..`).
4. Typer and lowering (`boot_lowers_..`, `boot_holds_cut_..`).
5. Then add `tests/codata.rs`'s programs to the corpus, so the comparisons
   cover them.
