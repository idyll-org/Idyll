# The Idyll Language Specification

**Status: draft.** This directory is the standard for Idyll: what a
conforming implementation accepts, refuses, and computes. Where the
tutorial, the docs and the compilers say something else, this is the text
that is meant to decide, once a disagreement is settled. Until then the
disagreement is written down (see *Divergences*), not settled silently.

## Chapters

| § | File | Subject | Status |
| --- | --- | --- | --- |
| 1 | [01-introduction.md](01-introduction.md) | Scope, conformance, notation | draft |
| 2 | [02-lexical.md](02-lexical.md) | Characters, tokens, comments, literals | draft |
| 3 | [03-layout.md](03-layout.md) | The layout rule | draft |
| 4 | [04-syntax.md](04-syntax.md) | The grammar of programs | draft |
| 5 | [05-modules.md](05-modules.md) | Modules, packages, names, `use`, visibility | draft |
| 6 | [06-core.md](06-core.md) | Core: the calculus every program elaborates to | draft |
| 7 | [07-types.md](07-types.md) | Typing: universes, functions, data, matching, totality | draft |
| 8 | [08-grades.md](08-grades.md) | Grades, boxes and linearity | draft |
| 9 | [09-effects.md](09-effects.md) | Effects, rows, handlers, `Div` | draft |
| 10 | [10-thunks.md](10-thunks.md) | `Thunk`, delay and force | draft |
| 11 | [11-elaboration.md](11-elaboration.md) | From the surface to Core: implicits, traits, records, codata, equations | draft |
| 12 | [12-dynamic.md](12-dynamic.md) | Dynamic semantics: what a program computes | draft, small-step operational (decided by Chris 2026-12-29; the proposal was [semantics-choice.md](semantics-choice.md)) |
| 13 | [13-macros.md](13-macros.md) | Macros, derives, `@cfg`, `includeStr` | draft |
| 14 | [14-cut.md](14-cut.md) | Cut, the intermediate language the runtimes take | draft |
| 15 | [15-glade.md](15-glade.md) | Glade, the bytecode runtime | draft |
| 16 | [16-silo.md](16-silo.md) | Silo, the native runtime | draft |
| 17 | [17-axcut.md](17-axcut.md) | AxCut, the lower IR of Glade and Silo (binds those two runtimes; not part of the language) | draft |
| — | [DIVERGENCES.md](DIVERGENCES.md) | Index of every divergence: where the spec, the docs, the compilers and the runtimes disagree | living |
| — | [divergences/](divergences/) | The divergence entries, one file per chapter (`divergences/NN.md`) | living |
| — | [conformance/](conformance/) | Programs every implementation must agree on | living |

## Conventions (every chapter follows these)

**Numbering.** Sections are numbered `§N.M.K` from the chapter number. A
reference to another part of the spec uses the number: "see §7.3.2".

**Normative words.** *must*, *must not*, *may*, *should* are used as in
RFC 2119, in lower case. A paragraph that starts **Note.** is informative:
it explains and never adds a requirement. So is every **Example.**

**Grammar.** Written in the EBNF of §1.4: `::=`, `|`, `x?`, `x*`, `x+`,
`( .. )` for grouping, terminals in `'quotes'`, token classes in
`UPPER_CASE`, nonterminals in `lower_case`. The virtual tokens the layout
rule inserts are written `⟨{⟩`, `⟨;⟩` and `⟨}⟩`.

**Judgments and rules.** Each judgment is introduced with its form and its
reading before any rule uses it. A rule is written as a display-math
fraction with its name on the right, and every rule has a unique name, by
which tests and other sections cite it:

```
$$
\dfrac{\Gamma \vdash f : (x :^{r} A) \to B \qquad \Gamma \vdash a : A}
      {\Gamma \vdash f\,a : B[a/x]}
\;\textsf{(T-App)}
$$
```

Rule names are `Prefix-Name` (§1.4.3): `L-` lexical (§2), `Lay-` layout
(§3), `N-` names and modules (§5), `T-` typing (§6, §7), `Sub-` subtyping
(§7.6), `Eq-` conversion (§7.5, §8, §9), `G-` grades (§8), `E-` effects
(§9), `El-` elaboration (§10, §11), `El-D-` derived forms (§11.3), `R-`
reduction (§12), `M-` macros (§13), `C-` Cut (§14), `AX-` AxCut (§17). §14,
§15, §16 and §17 also number **requirements** (**Requirement 15.1.1.**).

**Where each statement comes from.** A rule that the implementations
agree on is stated plainly. Each chapter ends with **Sources**: the files
of `compiler/`, `IdyllBoot/`, `idyll-eval/`, the docs and the runtimes it
was written from, so a reader can check it.

**Divergences.** Where the Rust compiler (`compiler/`), the bootstrap
(`IdyllBoot/`), the reference interpreter (`idyll-eval/`), the runtimes or
the docs disagree, or where something is unspecified, the text says so at
that point with a tag, **[D-N.k]** (chapter N, the k-th), and its entry,
`## D-N.k: title` in [divergences/NN.md](divergences/) (the file of chapter
N, two digits), gives the spec's text, each side (**Rust compiler**,
**IdyllBoot**, **Docs**, and **Runtimes** where they matter, with file and
line) and the **Options**, and, where it applies, which conformance
programs show it (**Programs**). [DIVERGENCES.md](DIVERGENCES.md) indexes
every entry by kind and by whether it waits on a decision, soundness holes
first. The spec
does not pick a side for a divergence unless Chris has decided it; the
entry says who decided and when. A spec statement that contradicts what a
compiler does is not a fix to that compiler: the mismatch is reported.

**Conformance.** Each chapter's rules are backed by programs in
`conformance/<chapter>/`, as §1.5 describes. A test names the sections and
rules it exercises.

## How to read the spec

Chapters 2–5 say what a program is as text. Chapter 6 defines Core, a small
dependently typed calculus with grades and effects, and chapters 7–10 its
type system. Chapter 11 says how each form of the surface language
elaborates to Core: the meaning of a surface program is the meaning of the
Core it elaborates to. Chapter 12 says what Core computes. Chapter 13 says
how macros and derives rewrite a program before it is checked. Chapters
14–16 say what the runtimes must do with the Cut a program is lowered to.
Chapter 17 defines AxCut, which Glade and Silo lower Cut to and compile: it
holds those two runtimes to one definition, and leaves any other runtime
free to compile Cut its own way.
