# 1. Introduction

**Status: draft.** This chapter says what the specification covers (§1.1),
what it means for an implementation to conform to it (§1.2), which
implementations of Idyll exist and what part each plays (§1.3), the
notation every chapter uses (§1.4), how the conformance programs back the
text (§1.5), and how the specification is versioned (§1.6).

## 1.1 Scope

**1.1.1 What the specification covers.** The specification defines the
Idyll programming language:

1. **The text of a program**: its characters and tokens (§2), the layout
   rule (§3), the grammar of a module (§4), and how modules make up a
   package and names are resolved (§5).
2. **Core** (§6): the small dependently typed calculus, with graded
   binders, effect rows, inductive families, codata and handlers, that
   every program elaborates to.
3. **The static semantics**: which Core is well typed (§7), with grades and
   linearity (§8), effects (§9) and thunks (§10); and how each form of the
   surface language elaborates to Core (§11).
4. **The dynamic semantics** (§12): what a program computes, as a
   small-step operational semantics of Core.
5. **Macros, derives, `@cfg` and `includeStr`** (§13): how a program is
   rewritten before it is checked.
6. **Cut and the runtimes**: the intermediate language a compiler hands a
   runtime, and what every runtime must do with it (§14); what is particular
   to Glade (§15) and to Silo (§16); and AxCut, the lower language Glade and
   Silo compile Cut through (§17), which binds those two runtimes and is not
   part of the language.

**1.1.2 The standard library.** `Std` is specified only where the language
depends on it:

- the **prelude**, `lib/Std/src/Prelude.idl`, which every module sees
  (§5.4);
- the **natives**, the `@native` declarations of `Std` whose meaning the
  language gives one by one (§6.3.4, §12, §14.9, §14.10);
- **`Std.Thunk`**, whose `delay`, `force` and `fix` the checker inserts and
  the machine computes (§10);
- the **effects of the world**, `Console`, `Fs`, `Process`, `Random`,
  `Time` and the others that the runtime handles rather than the program
  (§9.13, §14.12), and threads, channels and transactions (§9.14, §14.14);
- **`Std.Macro`**, the library a macro is written against and whose matcher
  runs pattern macros (§13).

The rest of `Std` (collections, numbers beyond the natives, text, parsing,
and so on) is a library written in Idyll, whose behaviour follows from its
source and this specification; its interfaces are not specified here.

**1.1.3 What is not covered.** The specification does not cover the
command-line interfaces of the `idyll` driver or of the tools (`idyll fmt`,
`idyll lint`, the language server, `idyllup`) except where a chapter says
so (the runtimes' command lines are in §15.3 and §16.3); the wording of
diagnostics (whether their categories are normative is [D-5.6]); the
speed, size or memory use of a program, except where a chapter states a
bound; or the editor integrations.

**1.1.4 The meaning of a program.** A program is read as text (§2–§5),
rewritten by its macros (§13), and elaborated to Core (§11). Its meaning is
the meaning of that Core: §7–§10 say whether it is well typed, and §12 says
what it computes. A compiler that runs programs through a runtime lowers
the Core to Cut (§14.8), and the runtime must compute what §12 says of the
Core (§14.16).

## 1.2 Conformance

**1.2.1 Implementations, compilers and runtimes.** An **implementation**
of Idyll is a program, or a set of programs, that takes the source of an
Idyll package and either refuses it or runs it. It is made of a
**compiler** (a *front end*: it reads, checks and elaborates a program,
and lowers it to Cut or runs it itself) and, where the compiler does not
run programs itself, a **runtime**, which reads Cut and runs it or builds
an executable from it.

**1.2.2 A conforming compiler.** A conforming compiler:

1. must **refuse** every program that the specification says is in error
   (§2–§11, §13): it must report at least one error, and must do so before
   any part of the program runs;
2. must **accept** every other program;
3. for every program it accepts, must either run it as §12 says or hand a
   runtime Cut that is well formed (§14.6) and keeps the guarantees of
   §14.8;
4. must compute what §13 says when a macro or a derive runs at compile time,
   within the bounds §13 gives.

**1.2.3 A conforming runtime.** A conforming runtime must meet §14.1.1:
accept every well-formed program of the Cut version it reads (§14.18),
refuse every text that is not well formed before running any of it, and
run every program it accepts with an observable outcome that §14.16 allows.
§15 and §16 add what Glade and Silo must also do.

**1.2.4 A conforming implementation.** An implementation conforms when its
compiler and runtime do: for every program, it refuses it exactly when the
specification says it is in error, and otherwise its run has an
**observable outcome** (what it writes to standard output and standard
error, and how it ends: an answer, `exit` with a status, or a stop, §14.11,
§14.16) that §12 allows for that program.

**1.2.5 Kinds of behaviour.** Every statement of the specification is of
one of these kinds:

- **Defined.** The specification says exactly what must happen. This is
  the default: a statement that is not marked otherwise is defined.
- **Implementation-defined.** The specification gives the possibilities or
  a bound, and each implementation must choose within them and document its
  choice. Example: the bound past which a usage count saturates (§8.1).
- **Unspecified.** The specification gives the possibilities, or bounds
  them, and an implementation may choose any of them, need not document its
  choice, and need not choose the same way each time. Examples: how far an
  erroneous token extends beyond its first character (§2.2), the order of
  the names `Fs.readDir` gives (§14.12, [D-14.6]). The text says
  *unspecified* where something is.
- **An error.** Of two kinds:
  - a **compile-time error**: the program must be refused (§1.2.2). Each
    chapter says which programs are in error; the stage at which an error is
    found (lexing, layout, parsing, renaming, checking, macro expansion) is
    named in the conformance programs (§1.5), but a compiler may report
    errors of several stages;
  - a **stop**: a program that has been accepted is stopped by an error of
    its own as it runs (dividing by zero, an index past the end, a
    resumption used twice, `fail`). A stop is an observable outcome, given
    by §12 and §14.11, not a licence to do anything else.
- **Input.** What depends on the world a program runs in (the time, random
  numbers, the files it reads, what a thread scheduler chooses) is input to
  the run. §14.16.2 lists what may differ between two runs of the same
  program for this reason.

The specification has no category of *undefined behaviour*: no statement
permits an implementation to do anything at all. Two cases are outside its
guarantees: what foreign code called through `Std.Ffi` does (§14.15.1), and
a program that depends on a `@terminating` promise that is false (§7.10.7,
[D-7.3]). A case the text does not yet decide is a gap, and is recorded as
a divergence (§1.3.3).

**1.2.6 Warnings.** A warning never changes whether a program is accepted
or what it computes. Whether the warnings an implementation gives are part
of conformance is not yet decided ([D-5.4], [D-5.6]); the conformance
programs state only what is refused, accepted and computed.

**1.2.7 Normative words.** *must*, *must not*, *should* and *may* are used
as in RFC 2119, in lower case. A paragraph that starts **Note.** is
informative: it explains and never adds a requirement. So is every
**Example.**, every section marked *informative*, and every
**Sources** section.

## 1.3 The implementations

**1.3.1 What exists.** Five programs implement Idyll or a part of it. Each
is held to this specification by the conformance programs (§1.5) and by the
tests named below.

| Implementation | Where | What it is | Its role |
| --- | --- | --- | --- |
| **The Rust compiler** | `compiler/`, driven by `idyll` (`idyll-driver/`) | the compiler of record: lexer, layout, parser, renamer, macro expander, checker and elaborator, lowering to Cut | **normative by test, today.** Where the specification is silent or a chapter says it was written from the compiler, its behaviour is what the text describes. Where the text speaks, the text decides; a mismatch is a divergence, not a silent fix of either. |
| **IdyllBoot** | `IdyllBoot/src` | the compiler written in Idyll, a port of the Rust compiler pass for pass | must agree with the Rust compiler program by program: tokens, layout, parse, renaming, typing (every error it reports) and evaluation (`compiler/idyllic/tests/boot.rs`). Its reference machine, `IdyllBoot/src/Machine.idl`, ports `idyll-eval` step for step, and runs its macros. |
| **idyll-eval** | `idyll-eval/` | the reference interpreter: a CEK machine for elaborated Core | **the machine of §12.** Chapter 12 states, as a small-step operational semantics, what this machine computes; a step of §12 is a step of the machine, and its steps are the unit in which compile-time runs (§13) and test runs are bounded. |
| **Glade** | repository idyll-org/Glade, `glade` | the default runtime: a register bytecode virtual machine with a JIT, a garbage collector and green threads | runs the REPL, `idyll run`, `idyll test` and debug builds; reads Cut (§14); §15. |
| **Silo** | repository idyll-org/Silo, `silo` | the release runtime: compiles Cut through LLVM to native executables and libraries | runs `--release` builds; reads Cut (§14); §16. |

**1.3.2 How they are compared.** The conformance programs are run on every
change (§1.5): by the Rust compiler, with each program that runs run on
idyll-eval and on Glade (`compiler/idyllic/tests/spec_conformance.rs`);
and by IdyllBoot, compared with the Rust compiler pass by pass
(`compiler/idyllic/tests/boot.rs`). idyll-eval and Glade are compared on
further programs (`idyll-eval/tests/spec.rs`), and Glade and Silo must
agree with each other (§16.1).

**1.3.3 Divergences.** Where the Rust compiler, IdyllBoot, idyll-eval, the
runtimes and the documentation disagree, or where behaviour looks
unintended or unsound, or where the specification has not decided, the
text says so at that point with a tag **[D-N.k]**: the k-th divergence of
chapter N. Each tag has an entry in `spec/divergences/NN.md` (the file of
chapter N), which gives:

- **Spec text**: what the specification says now;
- **Rust compiler** and **IdyllBoot**: what each does, with file and line
  (or "not checked");
- **Docs** (and **Runtimes**, where they matter): what the tutorial, the
  docs and the runtimes say or do;
- **Options**: the ways the divergence could be settled;
- where it applies, **Programs**: which conformance programs show it.

`spec/DIVERGENCES.md` indexes every entry, with its kind (a soundness hole,
a compiler bug, an IdyllBoot gap, documentation out of date, an undecided
design, or a disagreement between runtimes) and whether it waits on a
decision. The specification does not pick a side of a divergence unless
Chris has decided it; the entry then says who decided and when. A
conformance program whose result is not what the text says, because of a
divergence, names it in its header and is an expected failure until the
divergence is settled (§1.5.3).

**1.3.4 A divergent statement.** A statement tagged with a divergence is
the specification's present text and is provisional: it says what the
conformance programs test today, and may change when the divergence is
settled. An implementation that does otherwise at that point is in that
divergence, which is recorded, not hidden.

## 1.4 Notation

### 1.4.1 Grammars

Grammars are written in EBNF:

| Notation | Means |
| --- | --- |
| `x ::= α` | the nonterminal `x` is `α` |
| `α \| β` | `α` or `β` |
| `α β` | `α` followed by `β` |
| `x?` `x*` `x+` | zero or one, zero or more, one or more `x` |
| `( α )` | grouping |
| `'text'` | a terminal: the token (in §2, the characters) spelled `text` |
| `"text"` | in §4, a **soft keyword**: a `LOWER_IDENT` token with exactly that text, a keyword only where the grammar names it (§4.1.4) |
| `UPPER_CASE` | a token class (§2.12), such as `LOWER_IDENT`, `INT`, `OP` |
| `lower_case` | a nonterminal |
| `⟨{⟩` `⟨;⟩` `⟨}⟩` | the virtual tokens the layout rule inserts (§3) |
| `-- text` | a comment on the line it ends; `(* text *)` in §6 |

Chapters add to this, each saying so where it does:

- **The lexical grammar** (§2.1.5) is over characters, not tokens:
  `'a'..'z'` is any character from the first to the second inclusive,
  `U+XXXX` the character of that code point, `ANY` any character, and
  `x - y` any `x` that is not a `y`. Which pattern a token is read by is
  settled by the longest match and then by priority (§2.2). §14.3's
  grammar of Cut's tokens writes its character classes in `UPPER_CASE`
  (`LETTER`, `DIGIT`) and a range as `'A' .. 'Z'`.
- **The grammar of programs** (§4.1.2) reads the token stream after layout
  and macro expansion. It uses **parametrised nonterminals**, `block(X)`,
  `items(X)`, `block1(X)`, `items1(X)` and `commas(X)`, defined there, and
  families of nonterminals indexed by a subscript (`with_rhsₖ`, for
  `k ≤ 4`). `SEMI` is `';' | '⟨;⟩'`. Its **alternatives are ordered**: it is
  a parsing-expression grammar over tokens with full backtracking, `x*`
  takes as many as it can, and §4.10 lists the ambiguities this settles
  and where a parse commits.
- **Abstract syntax** (§6.3, Core; §14.3, Cut, in part) is a tree grammar:
  no precedence or concrete tokens are implied, and `⟦ … ⟧` marks a hint
  kept for printing only.
- §13 writes nonterminals in camelCase (`cfgAttr`, `macroCall`); they are
  nonterminals all the same.

### 1.4.2 Judgments and rules

A **judgment** is a relation written in a fixed form, such as
`Γ ⊢ M : A`. Each is introduced, with its form and how it is read, before
a rule uses it; the judgments of a chapter are listed at its start (§7.1,
§11.2.4, §13.1.2). A **rule** is written as a fraction in display
mathematics, the premises over the line and the conclusion under it, with
its name on the right:

$$
\dfrac{\Gamma \vdash M : (x :^{r} A) \to B \qquad \Gamma \vdash N : A}
      {\Gamma \vdash M\,N : B[N/x]}
\;\textsf{(T-App)}
$$

A rule with no premises is an axiom. A rule holds for every instance of its
metavariables (§1.4.4); premises are read left to right, and a premise that
solves or makes a metavariable does so for those after it (§7.1.2,
§11.2.3). Side conditions are written as premises in words. Every rule has
a name, unique in the whole specification, by which tests and other
sections cite it (`-- spec: §7.3.2 T-App`).

Other forms, each read as rules:

- a function defined by numbered equations, each equation a rule with a
  name of its own, as §3 defines the layout function *L*: such a rule may
  carry two names, a number and a word (`Lay-1, Lay-End`);
- a rule stated in words, its name in bold at the start of its paragraph or
  list item (**(G-LinUse)**, §8.10; **T-Unify-Nat**, §7.8.3; the
  well-formedness requirements of Cut, **C-Read-Version.** and the others,
  §14.6.1) or named in the text (`Eq-Refl`, `Eq-Sym`, `Eq-Trans`,
  `Eq-Cong`, §7.5.1);
- a rule marked *intended* (`G-LinClosure, intended`, §8.10) states what a
  divergence says is missing; it does not hold of the implementations
  today;
- a name ending in `-*` (`T-Unify-*`) names every rule with that prefix.

§14, §15 and §16 also state numbered **requirements** (**Requirement
15.1.1.**): requirements on a front end or a runtime that are not rules of
a judgment.

### 1.4.3 Rule names

A rule's name is `Prefix-Name`. The prefix says which part of the
specification it belongs to:

| Prefix | Part | Chapters |
| --- | --- | --- |
| `L-` | lexical structure | §2 |
| `Lay-` | the layout rule | §3 |
| `N-` | names: scopes, resolution, visibility | §5 |
| `T-` | typing (including `T-Ctx-` contexts and `T-Unify-` unification of indices) | §6, §7 |
| `Sub-` | subtyping and cumulativity | §7.6 |
| `Eq-` | conversion (definitional equality) | §7.5, §8, §9 |
| `G-` | grades, boxes and linearity | §8 |
| `E-` | effects, rows and handlers | §9 |
| `El-` | elaboration from the surface to Core | §10, §11 |
| `El-D-` | derived forms: rewritings of the surface before renaming | §11.3 |
| `R-` | reduction: the steps of the dynamic semantics | §12 |
| `M-` | macros, derives, `@cfg`, `includeStr` | §13 |
| `C-` | Cut: representations and well-formedness | §14 |
| `AX-` | AxCut: well-formedness (`AX-WF-`, `AX-Rep-`), the machine, linearity (`AX-L-`); binds Glade and Silo only | §17 |

§4 states no named rules: its grammar is its rules. Chapter 3 also names
its layout errors (`Lay-Err-Brace`, `Lay-Err-End`, `Lay-Err-Nested`, §3.7); those are names
of errors, not rules.

The checks a runtime makes when it reads Cut (§14.6.1) are named
`C-Read-` (`C-Read-Version`, `C-Read-Mu`, …).

### 1.4.4 Metavariables

Each chapter lists the symbols it uses; these hold throughout unless a
chapter says otherwise:

| Symbol | Ranges over | Defined |
| --- | --- | --- |
| `s`, `w` | text: sequences of characters | §2 |
| `τ`, `τ̄` | a token, a sequence of tokens | §2, §3 |
| `e`, `f`, `a` | surface terms; `p`, `q` surface patterns; `T`, `U` types written in the surface | §4, §11.2.1 |
| `x`, `y`, `z` | variables | §6.2.1 |
| `M`, `N`, `P` | Core terms | §6.2.1 |
| `A`, `B`, `C`, `T` | Core terms used as types | §6.2.1 |
| `ℓ`, `k` | universe levels: natural numbers | §6.2.1 |
| `r`, `s`, `q` | grades (§8): constants `0`, `1`, `ω`, ranges `lo..hi`, variables, `+`, `·` | §8.1, §8.2 |
| `ε`, `φ` | effect rows | §9.3 |
| `κ` | constants; `D` data types, `c` constructors, `K` codata types, `d` destructors, `E` effects, `op` operations, `f`, `g` recursive definitions | §6.2.1, §6.3.5 |
| `?m`, `?α` | metavariables | §6.2.1, §11.2.3 |
| `Γ`, `Δ` | contexts `· \| Γ, x :^{r} A`; `Δ` also telescopes | §7.2, §8.3, §6.2.1 |
| `Σ` | the signature of global declarations (§6.7, §7); in §11, the metavariable context | §6.7, §11.2.3 |
| `ρ`, `σ` | representations of Cut | §14.4 |

A bar marks a sequence: `x̄` is `x₁ … xₙ`, `M N̄` is `M N₁ … Nₙ`, and
`|x̄|` is its length. A prime or a subscript makes another metavariable of
the same kind (`M′`, `Γ₁`). `M[N/x]` is the substitution of `N` for `x` in
`M` (§6.5).

The judgment forms shared by chapters 7–12:

| Form | Reading | Section |
| --- | --- | --- |
| `⊢ Γ` | `Γ` is a well-formed context | §7.2 |
| `Γ ⊢ A type` | `A` is a type: `Γ ⊢ A : Type ℓ` for some `ℓ` | §7.3 |
| `Γ ⊢ M : A` | `M` is a pure term of type `A` | §7 |
| `Γ ⊢ M : A ! ε` | `M` is a computation of type `A` with effects `ε` | §9 |
| `Γ ⊢ A ≡ B` | conversion | §7.5 |
| `Γ ⊢ A ≤ B` | subtyping (cumulativity) | §7.6 |
| `Γ ⊢ e ⇝ M ⇒ A` | `e` elaborates to `M`, whose type is synthesised as `A` | §11.2.4 |
| `Γ ⊢ e ⇝ M ⇐ A` | `e` elaborates to `M`, checked against `A` | §11.2.4 |
| `M ⟶ M′` | `M` steps to `M′` | §12 |

In the surface language a graded binder `(x :^{r} A) → B ! ε` is written
`(x : [r] A) -> B ! ε`; an implicit one `{x : A}`, an auto one
`{auto x : A}` (§4.7, §11.2.1).

## 1.5 Conformance programs

### 1.5.1 The programs

The directory `spec/conformance/` holds the **conformance programs**:
programs every conforming implementation must agree on. Each is one file,
named in kebab-case for what it tests, under the directory of the chapter
whose rules it exercises (`spec/conformance/07-types/`, …), and starts with
a header of `--` comment lines that says what the implementation must make
of it. The header's grammar, in the notation of §1.4.1, and the further
rules a runner checks are in `spec/conformance/README.md`. In short:

- `-- spec:` names the sections and rules it exercises, by number and rule
  name (`-- spec: §7.3.2 T-App`); a rule is backed by the programs that name
  it. There is at least one such line.
- `-- expect:`, exactly one, says what must happen:
  - `accept`: it checks (warnings are allowed); it is not run;
  - `reject`: it is refused at compile time; `reject S`, refused at stage
    `S`: `lex`, `layout`, `macro`, `parse`, `rename`, or the checker's,
    `type`, or more narrowly `grade`, `effect`, `termination`, `coverage`;
  - `value V`: it checks, and its answer, as the REPL shows it, is `V` (the
    value alone, the value and its type as `idyll run` prints them, or
    `: T` for an answer with nothing to show);
  - `output`: it checks, runs to an end, and writes exactly the lines that
    follow, each written `-- | ` and the line;
  - `stop`: it is stopped by an error of its own (§1.2.5), having first
    written the `-- | ` lines, if any;
  - `exit N`: it ends itself with `exit`, with status `N`, having first
    written the `-- | ` lines, if any.
- `-- divergence: D-N.k` marks a program whose result is not what the
  specification says, because of the divergence [D-N.k] (§1.5.3).

After the header comes the program: declarations and, optionally, a final
expression, as `idyll run` takes a file.

**Example.** `spec/conformance/01-introduction/` holds a program for each
kind of expectation, among them:

```idris
-- spec: §1.5
-- expect: value 42 : Int
double : Int -> Int
double x = x + x

double 21
```

### 1.5.2 What they require

A conforming implementation must give, for every conformance program that
names no divergence, the result its header states. A program's meaning is
the meaning the rest of this specification gives it: the conformance
programs illustrate the rules and do not add to them, and where a program
and the text disagree, the disagreement is a defect of one of them, to be
recorded as a divergence.

### 1.5.3 Divergences: expected failures

A program that names a divergence stays among the programs. If it does not
give the stated result it is an **expected failure** (`XFAIL`); if it does,
an **unexpected pass** (`XPASS`), which says that the divergence may be
settled or that the tag is on a program that does not show it. A
divergence may be one implementation's alone: a program that names one of
IdyllBoot's gaps passes on the Rust compiler, and is an expected failure
only in the comparison with IdyllBoot. Such a tag is written with
` (IdyllBoot)` after it (`-- divergence: D-10.2 (IdyllBoot)`), and the Rust
runner then holds the program to its header as if it named none. A program that names no divergence
and fails, or whose header cannot be read, is a failure.

**Note.** The two compilers are held to the conformance programs on every
change: the Rust compiler by `compiler/idyllic/tests/spec_conformance.rs`,
each program that runs run on the reference interpreter (§12) and on Glade
(§15); and IdyllBoot by comparison with the Rust compiler, pass by pass, in
`compiler/idyllic/tests/boot.rs`, where a program that names a divergence
may differ without failing. A program is run on the reference interpreter
within 5 000 000 steps (one that needs more is taken not to finish) and on
Glade within 20 seconds; the reference interpreter does not run threads,
so a program that starts one is run on Glade alone ([D-14.9]).

## 1.6 Versions of the specification

**1.6.1 A draft.** The specification is a draft. It describes the language
as the source tree it is part of implements it, and changes with it: a
change to the language is a change to this text and to its conformance
programs, made together. The language and `Std` will still change before
Idyll 1.0, in ways that break programs, and so will the specification.

**1.6.2 Tied to the Idyll version.** The specification has no version
number of its own. The specification of a release of Idyll is the text in
that release's source (`spec/` at its tag): for a stable release the tag
`vX.Y.Z`, and for a nightly or edge build the commit it was built from
(`docs/RELEASING.md`). Today that is Idyll 0.1.0, not yet released.

**1.6.3 Cut's version.** Cut, the language a compiler hands a runtime,
carries its own version, written on its first line (§14.18), so that a
runtime and a compiler of different releases can tell whether they agree.
A change to Cut that a runtime could not read is a new version of Cut.

**1.6.4 Settling divergences.** A divergence is settled by a decision,
recorded in its entry with who decided and when; the text, the tests and
the entry then change together, and the tag goes from the text and the
programs. Until then the text is provisional at that point (§1.3.4).

## Sources

- `spec/README.md` (the conventions this chapter states in full) and
  `spec/conformance/README.md` (the header's grammar, the runners, the
  text of §1.5).
- `compiler/idyllic/tests/spec_conformance.rs`,
  `compiler/idyllic/tests/support/conformance.rs` and
  `compiler/idyllic/tests/boot.rs` (how the programs are run and compared).
- `idyll-eval/src/lib.rs` (the reference interpreter's description of
  itself), `idyll-eval/tests/spec.rs`.
- `IdyllBoot/src/Machine.idl` (the port of the reference machine).
- `docs/RELEASING.md` (release channels and tags).
- Chapters 2–16, for the notation each uses (§1.4) and the kinds of
  behaviour each states (§1.2.5).
