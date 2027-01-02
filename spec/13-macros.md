# 13. Macros, derives, `@cfg` and `includeStr`

**Status: draft.**

This chapter specifies everything that rewrites a program before, or
around, type checking: conditional compilation (`@cfg`, §13.2), embedded
files (`includeStr`, §13.3), macro calls and the tokens they are given
(§13.4), pattern macros (§13.5), procedural macros (§13.6), how expansion
proceeds and what it may spend (§13.7), derives (§13.8) and, informatively,
Lingua, the library of macros most programs meet them through (§13.9).

Every rewrite of this chapter happens at compile time. Each produces
ordinary Idyll — tokens that are then parsed, or declarations that are then
renamed — and what it produces is held to every rule of chapters 4–11 as
code written by hand is: **a rewrite can make a program be rejected, never
make an ill-typed program be accepted.** Where a rewrite runs Idyll code
(§13.6, §13.8) that code is run on the reference machine of §12; this
chapter states what is observable of that run (its answer, whether it
finished within its budget) and cites §12 for the rest.

## 13.1 Overview

### 13.1.1 Where each rewrite happens

A package is compiled through the following phases, in this order. The
phases this chapter defines are marked ★.

1. Lexing (§2) and layout (§3) of each module's file, giving a sequence of
   tokens with the virtual tokens ⟨{⟩, ⟨;⟩ and ⟨}⟩.
2. ★ **Macro expansion** (§13.4–§13.7), on the laid-out tokens of every
   module of the package at once.
3. Collection of fixity declarations (§4), from the expanded tokens.
4. ★ Parsing (§4), during which **`@cfg`** conditions are evaluated and
   what they leave out is dropped (§13.2).
5. ★ **Derives** written in Idyll are run (§13.8), and what they write is
   added to the parsed modules. (The built-in derives of §13.8.8 are
   written during phase 4.)
6. Renaming (§5), during which **`includeStr "path"`** is replaced by the
   text of the file (§13.3).
7. Dependency ordering, elaboration and type checking (§7–§11).

Consequences of this order that this chapter relies on:

* A macro call is expanded whether or not the declaration it is written in
  is left out by a `@cfg` (§13.2.5); what a macro writes may carry `@cfg`
  attributes of its own.
* A derive is given a declaration after its `@cfg`-guarded constructors
  have been dropped (§13.2.4), and before any name in it is resolved.
* `includeStr` is a renaming-time form: it is recognised only where the
  name `includeStr` is unbound (§13.3.1), which cannot be known earlier.

### 13.1.2 Judgments of this chapter

| Judgment | Reading | Section |
| --- | --- | --- |
| κ ⊢ c ⇓ b | under configuration κ the condition c evaluates to the truth value b | §13.2.3 |
| κ ⊢ c ⇑ | the condition c is ill-formed under κ (an error) | §13.2.3 |
| κ ⊢ A on | every `@cfg` attribute of the list A holds | §13.2.3 |
| D ⊢ includeStr s ⇝ t | in a module whose file is in directory D, `includeStr s` is the string t | §13.3 |
| π⃗ ; τ⃗ ⇒ β ; ρ⃗ | the pattern pieces π⃗ match a prefix of the token trees τ⃗, binding β and leaving ρ⃗ | §13.5.3 |
| β ⊢ ω⃗ ↦ τ⃗ | the transcriber ω⃗ under bindings β writes the token trees τ⃗ | §13.5.4 |
| Ω ⊢ m!(τ⃗) ⟹ ans | under the expansion state Ω the call of m on τ⃗ answers ans | §13.6, §13.7 |

Rules are named `M-…` (macros, including `@cfg` and `includeStr`). Each
rule name is unique in the specification.

### 13.1.3 Compile-time evaluation

A procedural macro (§13.6), a pattern macro's matcher (§13.5.6) and a
derive (§13.8) are Idyll programs run **while the package is compiled**:

1. a small program is written (its text is given in each section), checked
   against the package's *dependencies* (never against the package
   itself), and linked with them;
2. its final expression is evaluated by the **reference machine** of §12
   (the CEK machine over Core that `idyll-eval` implements), with the world
   *captured* (effects of the world, §9, are answered without touching the
   host; a compile-time program can print nothing and read no file);
3. the value it answers is read back by the compiler (§13.6.5, §13.8.5).

A **step** is one transition of that machine (§12); the step counts used
by the budgets of §13.7.5 are counts of those transitions.
**[D-13.1]** A compile-time run is also stopped, on hosts where the
compiler can read its own resident memory, once the process holds more
than 2 GiB (2 · 2^30 bytes) more than it did when the run started; the
check is made every 65,536 steps. Where the memory cannot be read, no
memory limit applies.

A compile-time run that does not finish within its budget, or that gets
stuck (§12), is an error at the call or `@derive` that started it; it never
makes the compiler fail to terminate.

## 13.2 Conditional compilation: `@cfg`

### 13.2.1 Syntax

```
cfgAttr   ::= '@' 'cfg' '(' cond (',' cond)* ')'
cond      ::= cfgName
            | cfgName '=' STRING
            | cfgName '(' (cond (',' cond)*)? ')'
cfgName   ::= LOWER_IDENT | UPPER_IDENT
```

`STRING` is a string literal without holes (§2); its value, not its
spelling, is the value compared. A `cfgName` is a single unqualified name
token: a keyword (§2) is not a `cfgName`, so `@cfg(where)` does not parse.
The grammar admits several `cond`s between the outer parentheses so that
an implementation can say what is wrong; a `@cfg` with more than one is
ill-formed (rule M-Cfg-Arity).

`@cfg` is written where an attribute is (§4): on a line of its own before
what it is on, or before it on the same line. Several `@cfg`s may stand on
one thing, among its other attributes, in any order.

### 13.2.2 Configurations

A **configuration** is a tuple

κ = ⟨os, arch, profile, backend, test, F⟩

where `os`, `arch`, `profile` and `backend` are strings, `test` is a truth
value and F is a finite set of **flags**, each a string of the form `name`
or `name=value`. The **family** of κ is `windows` if os = `windows` and
`unix` otherwise.

The **built-in keys** K and the values each can have, V(k), are:

| key k | V(k) | κ's component |
| --- | --- | --- |
| `os` | `linux`, `macos`, `windows`, `android`, `ios` | os |
| `arch` | `x86_64`, `aarch64` | arch |
| `family` | `unix`, `windows` | family(κ) |
| `profile` | `debug`, `release` | profile |
| `backend` | `glade`, `silo` | backend |

The configuration a package is compiled under is determined by the build
(the driver, §1); a conforming implementation must determine it as
follows.

* `os` and `arch` are those of the target: the host's, or those named by a
  target triple (`--target`). A triple's first component is the
  architecture (`arm64` meaning `aarch64`); its os is the first of
  `android`, `ios`, `darwin`/`macos` (meaning `macos`), `windows`, `linux`
  that starts one of its components. (Hosts and triples outside the table
  give whatever the host reports; such a configuration's `os = ".."`
  conditions can then never hold. Unspecified beyond that.)
* `profile` is `debug` unless the build is a release build.
* `backend` is `glade` or `silo`, the runtime the build's profile selects
  (§15, §16).
* `test` holds exactly when the package is the one `idyll test` is testing
  (never for its dependencies).
* F holds each flag turned on for the build (`--cfg fast`,
  `--cfg feature=gpu`, a profile's `cfg = "fast, feature=gpu"` in the
  manifest), and `feature=x` for each feature `x` of the package that is
  on (the package's defaults unless the build says otherwise, the ones
  named on the command line, and those any dependent asks for; features
  are additive). A flag list is split at `,`; in each item, white space
  around it is dropped, and an item `k = v` is kept as `k=v` with the
  white space around `=` and any `"` around `v` removed.
* The standard library is compiled with the target's `os` and `arch`, the
  profile `debug`, the backend `glade`, `test` false and no flags,
  whatever the build: it sees the platform only.
* A lone file and the REPL are compiled with the host's `os` and `arch`,
  `debug`, `glade`, `test` false and the flags given on the command line.

The configuration is part of what a compiled package is known by: two
builds of one package under configurations that differ are two builds.

### 13.2.3 Evaluation

The judgment κ ⊢ c ⇓ b evaluates a condition; κ ⊢ c ⇑ says it is
ill-formed. Exactly one of them holds for each κ and c. Write w for a
`cfgName`, s for the value of a `STRING`.

$$
\dfrac{w \in \{\mathtt{unix}, \mathtt{windows}\}}
      {\kappa \vdash w \Downarrow (\mathit{family}(\kappa) = w)}
\;\textsf{(M-Cfg-Family)}
\qquad
\dfrac{w \in \{\mathtt{debug}, \mathtt{release}\}}
      {\kappa \vdash w \Downarrow (\kappa.\mathit{profile} = w)}
\;\textsf{(M-Cfg-Profile)}
$$

$$
\dfrac{}
      {\kappa \vdash \mathtt{test} \Downarrow \kappa.\mathit{test}}
\;\textsf{(M-Cfg-Test)}
\qquad
\dfrac{w \in K \cup \{\mathtt{feature}\}}
      {\kappa \vdash w \Uparrow}
\;\textsf{(M-Cfg-BareKey)}
$$

$$
\dfrac{w \notin K \cup \{\mathtt{feature}, \mathtt{unix}, \mathtt{windows}, \mathtt{debug}, \mathtt{release}, \mathtt{test}\}}
      {\kappa \vdash w \Downarrow (w \in F)}
\;\textsf{(M-Cfg-Flag)}
$$

$$
\dfrac{k \in K \qquad s \in V(k)}
      {\kappa \vdash k = s \Downarrow (\kappa.k = s)}
\;\textsf{(M-Cfg-Key)}
\qquad
\dfrac{k \in K \qquad s \notin V(k)}
      {\kappa \vdash k = s \Uparrow}
\;\textsf{(M-Cfg-KeyValue)}
$$

$$
\dfrac{k \notin K}
      {\kappa \vdash k = s \Downarrow (k\mathtt{=}s \in F)}
\;\textsf{(M-Cfg-Pair)}
$$

In M-Cfg-Key, κ.`family` means family(κ). In M-Cfg-Pair, `k=s` is the
string of k, `=` and s with nothing between; in particular
`feature = "gpu"` holds exactly when `feature=gpu` ∈ F. The combinators
evaluate **every** argument, left to right, and are ill-formed if any
argument is (there is no short-circuit for errors):

$$
\dfrac{\kappa \vdash c_1 \Downarrow b_1 \quad \cdots \quad \kappa \vdash c_n \Downarrow b_n \qquad (n \ge 0)}
      {\kappa \vdash \mathtt{all}(c_1, \ldots, c_n) \Downarrow b_1 \wedge \cdots \wedge b_n}
\;\textsf{(M-Cfg-All)}
$$

$$
\dfrac{\kappa \vdash c_1 \Downarrow b_1 \quad \cdots \quad \kappa \vdash c_n \Downarrow b_n \qquad (n \ge 0)}
      {\kappa \vdash \mathtt{any}(c_1, \ldots, c_n) \Downarrow b_1 \vee \cdots \vee b_n}
\;\textsf{(M-Cfg-Any)}
\qquad
\dfrac{\kappa \vdash c \Downarrow b}
      {\kappa \vdash \mathtt{not}(c) \Downarrow \neg b}
\;\textsf{(M-Cfg-Not)}
$$

So `all()` holds and `any()` does not, under every configuration.

$$
\dfrac{\kappa \vdash c_i \Uparrow \quad (\text{some } i) \qquad f \in \{\mathtt{all}, \mathtt{any}\}}
      {\kappa \vdash f(c_1, \ldots, c_n) \Uparrow}
\;\textsf{(M-Cfg-Arg)}
\qquad
\dfrac{n \ne 1}
      {\kappa \vdash \mathtt{not}(c_1, \ldots, c_n) \Uparrow}
\;\textsf{(M-Cfg-NotArity)}
$$

$$
\dfrac{\kappa \vdash c \Uparrow}
      {\kappa \vdash \mathtt{not}(c) \Uparrow}
\;\textsf{(M-Cfg-NotArg)}
\qquad
\dfrac{f \notin \{\mathtt{all}, \mathtt{any}, \mathtt{not}\}}
      {\kappa \vdash f(c_1, \ldots, c_n) \Uparrow}
\;\textsf{(M-Cfg-Combinator)}
$$

An attribute holds when its one condition does. A list A of `@cfg`
attributes is **on** when every attribute in it holds; the empty list is on.

$$
\dfrac{\kappa \vdash c \Downarrow b}
      {\kappa \vdash \mathtt{@cfg}(c) \Downarrow b}
\;\textsf{(M-Cfg-Attr)}
\qquad
\dfrac{n \ne 1}
      {\kappa \vdash \mathtt{@cfg}(c_1, \ldots, c_n) \Uparrow}
\;\textsf{(M-Cfg-Arity)}
$$

$$
\dfrac{\text{for each } a \in A:\ \kappa \vdash a \Downarrow \mathit{true} \text{ or } \kappa \vdash a \Uparrow}
      {\kappa \vdash A\ \mathsf{on}}
\;\textsf{(M-Cfg-On)}
$$

Every ill-formed attribute that is evaluated must be reported as an error
(§13.2.6), and the program is rejected. For the purpose of deciding what
else to report, an ill-formed attribute is taken to **hold** (rule
M-Cfg-On), so that the one mistake is the only error. Two identical
reports of one ill-formed attribute are reported once.

### 13.2.4 What may carry `@cfg`

A `@cfg` may stand on exactly these:

1. a **top-level item** of a module (§4), or of a `module M where` written
   inside a file: a definition (its signature, or its first equation if it
   has none), `data`, `record`, `trait`, `instance`, `effect`, `use` (with
   or without `@pub`), and a `@test` definition;
2. a **`module M where`** block written inside a file, which leaves out the
   whole module;
3. a **record's field**, before the field;
4. a **data type's constructor**, in either form (`| @cfg(c) C fields`, or
   on the line before `C : t` in a `data T where` block), standing among
   the other attributes of the constructor (§13.8.3) in any order;
5. an **effect's operation**, on the line before it;
6. a **local definition**, in a `where` or a `let` (§4.3, *Local
   definitions*), on its signature or its first equation, with the meaning
   it has at the top level: the definition is not in the block at all.

A `@cfg` anywhere else is an error:

* on an expression (including a program's final expression): an error, "an
  expression has no attributes";
* on a fixity declaration: an error (fixities are collected before any
  condition is read, §13.1.1);
* on a `macro name where` declaration: an error (§13.5.1);
* on a pattern binding in `where` or `let` (`an attribute goes on a
  declaration; (a, b) = e binds a pattern`), on a trait's method
  signature, or on an instance's method: a parse error.

**Definitions.** A definition is its signature and its equations. A
`@cfg` written on the signature (or, for a definition without one, on its
first equation) is the whole definition's: when the item is left out, every
equation that follows it, has the same name and carries no `@cfg` of its
own is left out with it, up to the first item that is not such an
equation. A `@cfg` written on an equation that is not the first of its
definition is **[D-13.2]**: both implementations then leave out that
equation *and every later equation of the definition that carries no
`@cfg`*.

**Left out.** When the attributes of a thing are not on, the thing is
removed from the program as it is parsed: it is not renamed, not checked,
binds no name and cannot be named; a left-out field, constructor or
operation is not part of its record, type or effect, so a `case` need not
cover a left-out constructor (§7). Two declarations of one name are
allowed as long as no configuration keeps both: only what is kept is
checked for duplicates. A left-out constructor takes its other attributes
(those a derive would read, §13.8.3) with it.

A left-out `@test`, `instance`, `use` or `module` contributes nothing: the
names a left-out `use` would have brought are not in scope. A `@linear`
attribute on a left-out item still makes its module linear (§8). **Note.**
This is what both implementations do; it follows from `@linear` being a
property of the module rather than of the item.

### 13.2.5 When conditions are evaluated

Conditions are evaluated **during parsing** (§13.1.1, phase 4), after macro
expansion and before derives and renaming. Hence:

1. A macro call inside a declaration that is left out is still expanded,
   and its errors are still reported (it is expanded before its
   surroundings are parsed).
2. What a macro writes is parsed with its `@cfg`s, exactly as if written by
   hand.
3. What a derive writes is parsed under the same configuration as the
   module it is added to (its `@cfg`s are evaluated).
4. A `@cfg` on a constructor, field or operation is evaluated when that part
   is read, so an ill-formed one is an error even inside an item that is
   itself left out.
5. The items of a `module M where` that is left out are not evaluated:
   whether an ill-formed `@cfg` on such an item is reported is
   **unspecified** (neither implementation reports it).

### 13.2.6 Errors

Each is an error at the `@cfg`, or at the part of the condition named:

| Situation | Rule |
| --- | --- |
| more than one condition in one `@cfg` | M-Cfg-Arity |
| a bare built-in key, or bare `feature` | M-Cfg-BareKey |
| a built-in key with a value it can never have; the error lists V(k) | M-Cfg-KeyValue |
| `not` without exactly one argument | M-Cfg-NotArity |
| a combinator other than `all`, `any`, `not` | M-Cfg-Combinator |
| `@cfg` on an expression, fixity, macro, or a `let`'s or `where`'s pattern binding | §13.2.4 |

A flag that is not in F is not an error: it is off. A `feature = "x"` for
a feature the package's manifest does not declare is not an error at the
`@cfg` (the manifest's own check, of features named on the command line, is
the driver's, §1).

**[D-13.3]** IdyllBoot drops what is wrong with a `@cfg` read in a parse
alternative that is then given up; the Rust parser keeps it. No program is
known to tell them apart.

## 13.3 Embedding a file: `includeStr`

### 13.3.1 Form

`includeStr` is not a binding: it is a form recognised by the renamer (§5).
Let a term be an application e₁ e₂ (§4) where e₁ is the unqualified name
`includeStr` and **no binding of `includeStr` is in scope** at that point
(neither a local, nor a top-level definition, nor an import). Then:

* if e₂ is a string literal without holes (§2), possibly in parentheses,
  the term is replaced by a string literal whose value is the text of the
  file that literal names (§13.3.2–§13.3.3);
* otherwise (a name, any other expression, a string with holes) it is an
  error, "includeStr takes a path written out in full".

The unqualified name `includeStr` occurring where it is unbound and *not*
as the function of an application (`includeStr` alone, or as an argument)
is the same error. Where `includeStr` is bound, it is an ordinary name and
the binding wins, as any binding does (§5).

$$
\dfrac{\mathtt{includeStr} \notin \mathrm{dom}(\text{scope}) \qquad D \vdash \mathit{resolve}(s) = p \qquad \mathit{read}(p) = t}
      {D \vdash \mathtt{includeStr}\ \texttt{"}s\texttt{"} \leadsto \texttt{"}t\texttt{"}}
\;\textsf{(M-Include)}
$$

The replaced term is an ordinary string literal: it has type `String`
(§7) and leaves no trace of its origin at run time. `includeStr "a" "b"`
is the string applied to `"b"`, a type error.

### 13.3.2 Resolution

Let D be the directory of the module's file (a module written inside a
file has its file's directory). Let s be the literal's value, read as a
path.

1. If s is absolute, or the module has no file directory (a REPL entry, or
   a file given with no directory component), the path is s itself; a
   relative s is then taken from the compiler's working directory.
2. Otherwise the path is D joined with s. The directory the build was
   started in plays no part.

The path must name a file of the module's **include root** R(D), if the
module has a directory:

* the module's package: the nearest directory at or above D containing a
  file `Idyll.toml` or `Idyll.pkg`;
* failing that (a file of no package), D itself.

A repository around the package does not widen it: a `.git` above the
package plays no part. **[D-13.23]** IdyllBoot's include root is still the
nearest directory with a `.git`.

D is first made canonical (symbolic links and `..` resolved through the
file system). The path is made canonical in the same way, and it must lie
under R(D). **[D-13.4]** IdyllBoot resolves `..` as written and takes a
link as it is, where the Rust renamer asks the file system.

There is one exception: a canonical path under the `src` directory of a
directory whose `Idyll.toml` names its package `Std` may be embedded by any
module. Those are the standard library's sources, which every build has
anyway; IdyllBoot embeds them from beside itself.

A module with no directory has no include root and may name any file.

**Note.** So neither a package being built nor a dependency can embed a file
of the packages that use it, of another member of its workspace, or of the
folders it was copied into.

### 13.3.3 Reading

read(p) is defined when p names a **regular file** (not a directory, a
device or a pipe) of at most 16 MiB (16 · 2^20 bytes), whose bytes are
**valid UTF-8**. Its value is exactly those bytes as a string: no byte
order mark is removed, no line ending is changed, nothing is trimmed.

The file is read once, when the module is renamed. Each file embedded is
an **input of the build**: a compiled package records the canonical path
and a digest of each text it embedded (the 64-bit FNV-1a of its bytes), and
an implementation must recompile the package, and what depends on it, when
one of them no longer reads the same, though no `.idl` file changed.

### 13.3.4 Errors

All are reported at the argument of `includeStr`, during renaming:

| Situation | Message (in substance) |
| --- | --- |
| not a string literal written out; or `includeStr` unapplied | includeStr takes a path written out in full |
| no such file | cannot embed P: (why); no such file |
| a directory, a device, larger than 16 MiB, not UTF-8 | cannot embed P: (why); cannot be read as text |
| outside the include root | cannot embed P: it is outside R |

P is the path looked for (after step 2 of §13.3.2). After any of these
the term is taken to be `""`, so that checking can go on.

## 13.4 Macro calls and their tokens

### 13.4.1 Calls

A **macro call** is found in the laid-out tokens (§3) of a module, not in
its parse. It is the sequence

```
macroCall ::= macroName '!' OPEN tokens CLOSE
macroName ::= LOWER_IDENT | QUAL_LOWER            -- e.g. vec, Lingua.pass
OPEN      ::= '(' | '[' | '{'
```

subject to the lexical conditions:

* the `!` begins at the byte where the `macroName` token ends (no space
  between them); `a ! e`, with a space, is an effect annotation (§9),
  never a call;
* `OPEN` is the token immediately after the `!` (white space between them
  is allowed); and
* `CLOSE` is the bracket that matches `OPEN`, counting `(`, `[`, `{` and
  their closers alike, ignoring the virtual tokens.

A name token followed by a touching `!` and no bracket is not a call. A
call's **name** is its `macroName` as written; its **input** is the tokens
strictly between `OPEN` and `CLOSE`; the kind of bracket used does not
reach the macro.

Calls are found **outermost first**: the scan resumes after a call's
`CLOSE`, so a call written inside another call's brackets is part of the
outer call's input and is the outer macro's to pass on (it is expanded only
if it is written out again, §13.7.3).

**Position.** A call stands in **item position** when it is the first token
of its module, or when the token before it is ⟨;⟩, `;` or ⟨{⟩; otherwise it
stands in **expression position**. Item position covers a declaration's
place, the start of a `case` alternative, the start of a laid-out line of a
`let` or `where` block, and also the start of a program's final expression.
What a call answers is spliced according to its position (§13.7.2).
**[D-13.5]** docs/MACROS.md says a call where an expression goes answers an
expression, parenthesised; a call that *starts* an expression standing as
an item (a program's final expression `m!(..) * 2`) is spliced unparenthesised
by both implementations.

### 13.4.2 Token trees

What a macro is given and answers is a list of **token trees**, the type
`Std.Macro.TokenTree` (lib/Std/src/Macro.idl):

```idris
data Loc = At Int Int | Nowhere
data Delim = Paren | Bracket | Brace
data TokenTree
  = Word String Loc  | Punct String Loc | Str String Loc
  | Chr Char Loc     | Num Int Loc      | Real Float Loc
  | Group Delim (List TokenTree) Loc
  | Laid (List (List TokenTree)) Loc
  | Code String
  | Fail String Loc
```

The **reflection** ⟦τ⃗⟧ of a sequence of laid-out tokens is the list of
token trees defined by these equations, applied left to right:

| Token(s) | Tree |
| --- | --- |
| `(` … `)`, `[` … `]`, `{` … `}` | `Group Paren/Bracket/Brace` ⟦inside⟧ at the span from opener to closer |
| ⟨{⟩ i₁ ⟨;⟩ i₂ ⟨;⟩ … iₙ ⟨}⟩ | `Laid` [⟦i₁⟧, …, ⟦iₙ⟧], the items split at the block's own ⟨;⟩s (an empty last item is dropped) |
| ⟨;⟩ outside a block it separates | `Punct ";"` |
| a string literal without holes | `Str` of its **value** (escapes decoded) |
| a string literal with holes | `Code` of its source text, whole |
| a character literal | `Chr` of its value |
| an integer literal whose value fits a 64-bit signed integer | `Num` of its value (`0x`, `0o`, `0b`, `_` read) |
| any other integer literal | `Code` of its source text |
| a float literal | `Real` of its value |
| any other token whose source text starts with a letter or `_` | `Word` of its source text |
| any other token | `Punct` of its source text |

So keywords (`let`, `where`, `case`, `Type`), `_` and qualified names
(`Std.Num`, one token) are `Word`s; operators, `=`, `->`, `|`, `,`, `;`,
`@`, `$`, `#` are `Punct`s. An array literal's `#[` is a `Punct "#"`
followed by a `Group Bracket`. "Letter" means a Unicode alphabetic
character **[D-13.6]**.

A closer with no opener, or an opener with no closer, in the input is an
error at that token ("a closing bracket with no opening one", "a bracket
that is not closed"); the call is not run.

**Laid blocks.** Layout opens a block after `where`, `of`, `let` and `with`
(§3). Inside a call's explicit brackets the layout rule is still in force
for such blocks, so code written inside a call reaches the macro intact as
`Laid` trees. `Std.Macro.unlaid` flattens them for a macro whose language
has no blocks. A `Laid` tree a macro answers is written back as explicit
braces, `{ a; b }` (§13.7.1), which mean the same (§3).

### 13.4.3 Locations

`At a b` is the span of the token in the compiler's single address space of
all source files of the compilation (§2); a ≤ b. The numbers are
implementation-specific and a macro must not depend on their values, only
pass them on. A token a macro makes up carries `Nowhere`, and stands at the
call. A token whose `Loc` a macro keeps is, after splicing, given back the
span it was written at (§13.7.2), so that errors in code a macro passed
through are reported where the caller wrote it.

## 13.5 Pattern macros

### 13.5.1 Declaration

**Note.** The editor's tree (`idyll tree`, which the language server reads)
does not read a pattern macro or an item that starts with a call yet
[D-13.22]; both compilers do.

```
macroDecl ::= 'macro' LOWER_IDENT 'where' ⟨{⟩ rule (⟨;⟩ rule)* ⟨}⟩
rule      ::= '(' pattern ')' '=>' transcriber
```

`macro` is a soft keyword: the sequence above is a macro declaration
exactly where `macro` is the first token of a line in item position (§13.4.1)
and is followed by a lower-case name, `where` and a **laid-out** block. A
`macro m where` followed by an explicit `{` is an error ("macro m is
written `macro m where` and its rules, one to a line"). **[D-13.20]**
Since every `Laid` or `Group` tree a macro answers is written with
explicit braces (§13.7.1), only an answer's `Code` text, with its own line
breaks, can declare a pattern macro: a pattern macro cannot write one. A
rule's
transcriber is the rest of its laid-out line (with any more-indented
continuation lines).

Macro declarations are found and **removed from the tokens** of every module
of the package before any call is run, wherever they stand (at the top
level, inside `module M where`, or in a local `where` block). They are not
declarations of the parsed program and bind no name of §5.

* **Scope.** A pattern macro is the package's: it may be called in every
  module of the package that declares it, before or after its declaration,
  and in no other package. A pattern macro takes precedence over a
  procedural macro of the same name (§13.6.1). Only an unqualified call
  name finds a pattern macro.
* **Duplicates.** Two declarations of one name in a package are an error
  at the second ("macro m is declared twice"), unless their rules are the
  same token for token (as when a call that wrote one is run again).
* **Written by a macro.** A call in item position may answer a pattern
  macro's declaration; it is taken out of the answer and joins the
  package's macros (§13.7.3).
* **`@cfg`.** A `@cfg` on a `macro` declaration is an error ("@cfg goes on
  a declaration, not a macro"), and the `@cfg` is removed with the macro so
  that it is not left on the next declaration.
* **Other attributes.** **[D-13.7]** Any other attribute before `macro`
  (`@pub`, say) is not an error: it is left in the tokens, and attaches to
  whatever declaration follows.

### 13.5.2 Patterns

A rule's pattern is read, as token trees, into **pieces**:

```
piece    ::= '$' NAME ':' KIND               -- Var x k
           | '$' NAME                        -- Var x tt
           | '$' '(' piece* ')' SEP? OP      -- Again
           | '(' piece* ')' | '[' piece* ']' | '{' piece* '}'   -- Within
           | token tree                      -- Exact
OP       ::= '*' | '+' | '?'
SEP      ::= any Punct other than '*', '+', '?'
KIND     ::= Word
```

`NAME` and `KIND` are `Word`s; the `:` is a `Punct`. A `$` not followed by
a name, or by a parenthesised group and an `OP` (with at most one `SEP`
between), is an `Exact` `$`. A `Laid` tree in a pattern is an `Exact` tree.

A pattern is laid out like any other tokens (§3), inside its parentheses:
**[D-13.21]** a layout keyword in it (`of`, `where`, `let`, `with`) opens a
block there, so `(case $s:tt of $alts:tt)` is the pieces `case`, `$s`,
`of` and one `Exact` `Laid` tree holding `$alts:tt`, which matches only
that very block.

The **fragment kinds** are:

| kind | takes |
| --- | --- |
| `tt` | exactly one token tree |
| `ident` | one `Word` (a name, a qualified name or a keyword) |
| `lit` | one `Str`, `Num`, `Chr` or `Real` (not `True`, not `-1`) |
| `term`, `type`, `pat` | one or more token trees, up to (not including) the first `,` or `;` at this level, the next token the pattern wants, or the end (§13.5.3) |

A `term`, `type` or `pat` fragment is not parsed when it is matched; it is
checked when the answer is parsed. **[D-13.8]** Any other `KIND` word
(`expr`, a misspelling) is accepted and behaves as `term`.

### 13.5.3 Matching

Matching is deterministic and does not backtrack: each piece takes what it
takes and the next piece starts after it. Bindings β are finite sequences
of x ↦ once(σ⃗) (σ⃗ the token trees taken) and x ↦ times(β₁ … βₙ) (the
bindings of each time a repetition matched). Write text(t) for a tree's
text as `Std.Macro.text` writes it; two trees are the **same** when their
texts are equal (their `Loc`s are ignored).

The **stop** of a piece sequence is the tree the next piece wants first:
stop(Exact t · π⃗) = t; stop(Again (Exact t · π⃗′) sep op · π⃗) = t;
otherwise none. The **taking** function for kind k, given stop s and input
τ⃗, is

* take_tt(s, t·ρ⃗) = (t, ρ⃗);
* take_ident(s, t·ρ⃗) = (t, ρ⃗) if t is a `Word`; undefined otherwise;
* take_lit(s, t·ρ⃗) = (t, ρ⃗) if t is a `Str`, `Num`, `Chr` or `Real`;
* for any other k: let σ⃗ be the longest prefix of τ⃗ none of whose trees is
  `Punct ","`, `Punct ";"` or the same as s; take_k(s, τ⃗) = (σ⃗, rest) if σ⃗
  is non-empty, and is undefined otherwise;
* take_k(s, ε) is undefined.

$$
\dfrac{}
      {\varepsilon \,;\, \vec\tau \Rightarrow \varepsilon \,;\, \vec\tau}
\;\textsf{(M-Match-Nil)}
\qquad
\dfrac{\mathit{text}(p) = \mathit{text}(t) \qquad \vec\pi \,;\, \vec\tau \Rightarrow \beta \,;\, \vec\rho}
      {\mathsf{Exact}\,p \cdot \vec\pi \,;\, t \cdot \vec\tau \Rightarrow \beta \,;\, \vec\rho}
\;\textsf{(M-Match-Exact)}
$$

$$
\dfrac{d = e \qquad \vec\pi_1 \,;\, \vec\sigma \Rightarrow \beta_1 \,;\, \varepsilon \qquad \vec\pi \,;\, \vec\tau \Rightarrow \beta_2 \,;\, \vec\rho}
      {\mathsf{Within}\,d\,\vec\pi_1 \cdot \vec\pi \,;\, \mathsf{Group}\,e\,\vec\sigma \cdot \vec\tau \Rightarrow \beta_1\beta_2 \,;\, \vec\rho}
\;\textsf{(M-Match-Within)}
$$

$$
\dfrac{\mathit{take}_k(\mathit{stop}(\vec\pi), \vec\tau) = (\vec\sigma, \vec\tau') \qquad \vec\pi \,;\, \vec\tau' \Rightarrow \beta \,;\, \vec\rho}
      {\mathsf{Var}\,x\,k \cdot \vec\pi \,;\, \vec\tau \Rightarrow (x \mapsto \mathsf{once}(\vec\sigma))\,\beta \,;\, \vec\rho}
\;\textsf{(M-Match-Var)}
$$

$$
\dfrac{\mathit{rep}(\vec\pi_1, \mathit{sep}, \vec\tau) = (\beta_1 \ldots \beta_n, \vec\tau') \qquad \mathit{ok}(\mathit{op}, n) \qquad \vec\pi \,;\, \vec\tau' \Rightarrow \beta \,;\, \vec\rho}
      {\mathsf{Again}\,\vec\pi_1\,\mathit{sep}\,\mathit{op} \cdot \vec\pi \,;\, \vec\tau \Rightarrow [x \mapsto \mathsf{times}(\beta_1 \ldots \beta_n) \mid x \in \mathit{vars}(\vec\pi_1)]\,\beta \,;\, \vec\rho}
\;\textsf{(M-Match-Again)}
$$

where ok(`*`, n) always, ok(`+`, n) iff n ≥ 1, ok(`?`, n) iff n ≤ 1;
vars(π⃗) lists, in order, the names of every `Var` in π⃗ including inside
`Within` and nested `Again`; and the repetition function is

* rep(π⃗, sep, τ⃗) = (β · B, ρ⃗′′) if π⃗ ; τ⃗ ⇒ β ; ρ⃗ with |ρ⃗| < |τ⃗| (the match
  took something), where
  * if sep is none: (B, ρ⃗′′) = rep(π⃗, sep, ρ⃗);
  * if ρ⃗ = t · ρ⃗′ and t is the same as sep: (B, ρ⃗′′) = rep(π⃗, sep, ρ⃗′);
  * otherwise B = ε and ρ⃗′′ = ρ⃗;
* rep(π⃗, sep, τ⃗) = (ε, τ⃗) otherwise.

So a repetition is greedy, a separator is taken whenever one follows a
match, and a separator after the last match is taken too, so a **trailing
separator is accepted** **[D-13.9]**. No other rule applies: if none
applies, the pattern does not match.

A rule **matches** a call's input τ⃗ when π⃗ ; τ⃗ ⇒ β ; ε (the whole input is
consumed).

### 13.5.4 Transcription

A transcriber ω⃗ is the token trees after `=>`. β ⊢ ω⃗ ↦ τ⃗ is the function
`Std.Macro.filled`, defined by these equations (the first that applies):

1. `$ x` with β(x) = once(σ⃗): σ⃗, **exactly as taken**, followed by the
   rest. Nothing is added around σ⃗: a `term` piece is put in as it was
   written, not as one parenthesised term (so `$x * 2` with
   x ↦ `1 + 2` writes `1 + 2 * 2`).
2. `$ x` with β(x) = times(…): an error at x, "$x was matched again and
   again: write it inside $( … )*".
3. `$ x` with x unbound: `$ x` itself, unchanged. (What it then means is
   whatever the answer's parse makes of it, normally an error.)
4. `$ ( ω⃗₁ ) sep? op` (op ∈ `*`, `+`, `?`): let x be the first name written
   after a `$` anywhere in ω⃗₁ (inside groups too) whose binding in β is
   times(β₁ … βₙ); if there is none, an error at the group, "nothing inside
   this $( … ) was matched again and again". Otherwise the result is
   ω⃗₁ transcribed n times, the i-th time under βᵢ′ · β, where βᵢ′
   concatenates, for each binding y ↦ times(γ₁ … γₘ) in β in order, γᵢ if
   i ≤ m; with sep (if any) between consecutive copies.
5. `$ ( ω⃗₁ )` not followed as in 4: a `$` and the group, transcribed.
6. `Group d ω⃗₁`: `Group d` of ω⃗₁ transcribed, its `Loc` kept;
   `Laid` items: each item transcribed.
7. any other tree: itself, its `Loc` kept.

**[D-13.10]** In equation 4 the number of copies comes from one name only.
Names of other repetitions are given their i-th time if they have one: a
repetition of *more* times than the one that drives the count is silently
cut short, and one of *fewer* times falls back, after its last time, to its
whole binding, and so to the error of equation 2.

### 13.5.5 Rule selection

`Std.Macro.rules name block input` tries the rules in the order written:
the answer of the call is the transcription of the **first** rule whose
pattern matches the input (§13.5.3). If none does, the call fails with
"no rule of m matches T", T the input's text.

A rule that is not `( … ) => …` is read as a rule whose pattern is empty
and whose transcriber is a `Fail` "a rule is (pattern) => what it writes"
at the rule. **[D-13.11]** So a malformed rule is reported only when a
call with an **empty** input reaches it; any other call passes it over.

### 13.5.6 How a pattern macro is run

A pattern macro needs no compiled code of its own. A call `m!(…)` of the
package's pattern macro m is run as the procedural macro
`Std.Macro.rules "m" B` (§13.6), B being m's rules reflected as one `Laid`
tree, on the reference machine, under every budget of §13.7.5. **Note.**
The matcher is quadratic in the length of the input; with the step
limit of §13.7.5 an input of some thousands of tokens can run out of steps.

## 13.6 Procedural macros

### 13.6.1 Macro functions and how a call finds one

A **procedural macro** is an ordinary function of type

    List Std.Macro.TokenTree -> List Std.Macro.TokenTree ! Std.Macro.Expand

(§9: its effects are exactly `Expand`; functions whose effects are a row
variable may be called inside it, §9). There is no `macro` keyword for it
and no attribute: any function whose type checks against that type, by
§7, §9 and §11, is one. In particular a pure or polymorphic function is:
`use Std.Collections.List (reverse)` makes `reverse!(3 - 1)` the
expression `1 - 3`.

**Staging.** A macro function must come from a package the calling package
depends on (Std included): it is compiled before the package that calls
it, so a package never runs part of itself.

**Imports.** A procedural macro is imported as the function it is, by its
name **without** `!`; the `!` is written at the call only:

```idris
use Lingua (syntax, lang, pass)     -- the functions
pass! { … }                          -- the call
```

A path call (`Lingua.pass! { … }`, `Std.Macro.quote! { … }`) needs no
`use`; an alias works as for any name (`use Std.Macro as M`, then
`M.quote! { … }`).

**Finding the function (rule M-Find).** For a call with name n in module
M, let U(M) be the text of the `use` declarations of M's file that the
calling program may see:

* a `use` whose first token is the first of an item (preceded by ⟨;⟩ or
  ⟨{⟩, or first in the file) **[D-13.12]**;
* whose path starts with the name of a direct dependency of the package,
  with `Std`, or with an alias or last name a `use` kept before it gave.

`use`s of modules of the package itself are never in U(M). The function is
what n means in the program

```
U(M)
Std.Macro.expanding settled scope fresh (n) input
```

renamed and checked (§5, §11) as a package of one module against the
calling package's dependencies. If n is not in scope there, the call is
**set aside** until the package is settled (§13.7.4: a macro's answer may
yet declare a pattern macro of that name), and is then an error, "no macro
n in scope". If n is in scope but the program does not check (n has another
type), the call is an error, "n! could not be run: …", saying the type n
should have.

$$
\dfrac{\text{m is not a pattern macro of the package} \qquad U(M) \vdash n \Rightarrow f : \mathtt{List\ TokenTree} \to \mathtt{List\ TokenTree} \,!\, \{\mathtt{Expand}\}}
      {M \vdash n\texttt{!} \ \text{finds}\ f}
\;\textsf{(M-Find)}
$$

### 13.6.2 The `Expand` effect

```idris
effect Expand where
  fail   : {a : Type} -> String -> a
  failAt : {a : Type} -> Loc -> String -> a
  warn   : String -> ()
  fresh  : String -> String
  lookup : String -> Maybe Datum
  define : String -> Datum -> ()
```

A call is run as `Std.Macro.expanding settled Σ k f ⟦input⟧`, which handles
`Expand` with `Std.Macro.ran` (an ordinary handler in Idyll, §9) and
answers a value of

```idris
data Expansion
  = Answered (List TokenTree) (List (String, String)) (List String) Int
  | Waiting String
  | Failed Loc String
```

The handler gives the operations this meaning (observable through the
answer; the dynamic semantics of the handler is §9 and §12):

| Operation | Meaning |
| --- | --- |
| `fail s` | the run ends: `Failed Nowhere s`, reported at the call |
| `failAt l s` | the run ends: `Failed l s`, reported at l (and the call) |
| `warn s` | a warning s is recorded, and the run goes on with `()` |
| `fresh s` | answers s ++ `'` ++ show(k), and k goes up by one |
| `lookup x` | if x ∈ dom(Σ): `Just Σ(x)`; else if settled: `Nothing`; else the run ends `Waiting x` |
| `define x d` | records x ↦ d, and the run goes on with `()` |

where Σ is the package's compile-time bindings so far (§13.6.3) and k the
package's next fresh number. A run that returns `ts` answers
`Answered ts ds ws k′` (its definitions, each datum written as Idyll source
by `Std.Macro.datumSource`, its warnings and the next fresh number), unless
`ts` has a `Fail s l` among its **top-level** trees, in which case it answers
`Failed l s` for the first. **[D-13.13]** A `Fail` nested inside a `Group` or
`Laid` of the answer is not found there, and the answer is then reported as
"answered something that is not tokens".

The same handler is available to a macro's own tests (`Std.Macro.ran`),
with no compiler.

### 13.6.3 Compile-time bindings

A **datum** is a value of

```idris
data Datum = Sym String | Str String | Int Int | Bool Bool
           | List (List Datum) | Rec (List (String, Datum))
           | Tag String (List Datum) | Code (List TokenTree)
```

`trait Reflect a` (`toDatum`, `fromDatum : Datum -> Result String a`)
converts a type to and from data; `@derive(Reflect)` (§13.8) writes its
instance, each constructor a `Tag` of its name and its fields' data.
`defineAs x v = define x (toDatum v)`; `lookupAs x` is `lookup x` read with
`fromDatum`, an `Err` if nothing is defined as x.

The package's bindings Σ are a finite map from names to data, starting
empty. Each answered call's definitions are added in order, a later
definition of a name replacing an earlier one. **The order calls are
written in does not matter**, only what they define: a `lookup` of a name
not yet defined sets the call aside until it is (§13.7.4), and only when
nothing more can be defined is it answered `Nothing`.

Bindings are per package and per compilation: not exported to dependent
packages, not scoped by module, not kept between builds.

### 13.6.4 `quote!`

`Std.Macro.quote` is a procedural macro (import it with
`use Std.Macro (quote)`). `quote! { … }` writes, as one `Code` tree, the
Idyll expression of type `List TokenTree` that builds the trees written,
each with `Loc` `Nowhere`, where:

* `$x` (x a name) puts in `Std.Macro.tokensOf x`, the trees of x's value
  through `trait ToTokens` (`TokenTree`, `List a`, `Int` as a `Num`, `Bool`
  as a `Word`, `String` as a `Str`);
* `$( e )` puts in `Std.Macro.tokensOf (e)` for an expression e.

Layout is off inside the braces (§3), so declarations in a quote are
separated by `;`. Outside a macro `quote!` is an ordinary expression:
`Std.Macro.spaced quote! { f (x + 1) }` is `"f (x + 1)"`.

### 13.6.5 Reading the answer back

The value of the run is read back by the compiler:

* `Answered ts ds ws k′`: ts is converted to the compiler's trees (§13.7.1);
  each (x, d) of ds is added to Σ; each warning is reported at the call as
  "m!: w"; the next fresh number becomes k′.
* `Waiting x`: the call is set aside (§13.7.4). Nothing it did is kept.
* `Failed l s`: an error "m!: s" at l if l is a place in the program, and at
  the call otherwise (with the call labelled when l is used).
* anything else (a tree the compiler cannot read): an error "m! answered
  something that is not tokens".

A call that fails is replaced by **no tokens**. **[D-13.14]** An expression
call so becomes `()` (§13.7.2), which can add a second, spurious, error.

## 13.7 Expansion

### 13.7.1 Writing an answer as text

The answered trees are written as text, then lexed and laid out (§2, §3) as
a **file of their own**, named `<expanded m! at F:L>` (F the calling file's
name, L the call's line), so that an error in what a macro wrote points
into that file.

The text is written as follows. Each tree is written as `Std.Macro.text`
would, except that a `Str` is written with every `$` escaped (so it never
opens a hole), a `Laid` is written `{ a; b }` and a `Fail` cannot occur.
Trees are separated by one space except that a `Punct "!"` after a
name-ending character, a `Group` after such a `!`, and a `Word` after `@`
are written touching. In **item position** only, a `Punct ";"` at the top
level is written as a line break, and a `Code` tree is written on a line of
its own when it follows another `Code` tree (and after a space otherwise),
so that made-up code and passed-through tokens can make one declaration.
Elsewhere the whole answer is one line.

If lexing that file reports anything, the call is an error "what m! wrote
is not Idyll". The file's own outermost block (§3) is removed, and empty
items (⟨;⟩ at either end, two in a row) are removed.

Each token of the file that was written from a tree with `At a b` gets
back the span a..b, if a and b are in one source file of the compilation;
every other token keeps its place in the expansion file.

### 13.7.2 Splicing

Let τ⃗ be the tokens of the answer, after §13.7.1 and §13.7.3. The call's
tokens (name through `CLOSE`) are replaced:

$$
\dfrac{\text{the call is in item position}}
      {\ldots\ n\texttt{!}\,(\ldots)\ \ldots \;\leadsto\; \ldots\ \vec\tau\ \ldots}
\;\textsf{(M-Splice-Item)}
\qquad
\dfrac{\text{the call is in expression position}}
      {\ldots\ n\texttt{!}\,(\ldots)\ \ldots \;\leadsto\; \ldots\ \texttt{(}\,\vec\tau\,\texttt{)}\ \ldots}
\;\textsf{(M-Splice-Expr)}
$$

In item position an empty answer also removes the ⟨;⟩ or `;` that followed
the call, so that no empty declaration is left. The parentheses of
M-Splice-Expr stand at the call's start and end.

Calls in a module are spliced from the module's end towards its start, so
that each splice leaves earlier calls' positions unchanged. The result is
then parsed (§4) as if written so.

### 13.7.3 Nested expansion

After an answer has been written and laid out:

1. if the call was in item position, the pattern-macro declarations in it
   are taken out (§13.5.1) and join the package's macros;
2. the calls in it are found (§13.4.1) and each is run, in order, at
   **depth** d + 1 (the outer call being at depth d; calls written in the
   package are at depth 0), and spliced into it (§13.7.2). These calls see
   the same `use`s U(M) as the outer call.

A call at depth greater than **64** is an error, "m! expands into itself
more than 64 deep", and is replaced by no tokens. If any call nested in an
answer is set aside (`Waiting`), the outermost call written in the package
is set aside as a whole and will be run again from its start; what the
runs before had defined, and the fresh numbers they used, are kept, and a
warning they gave may be reported again **[D-13.15]**.

### 13.7.4 Rounds, order and settling

The expansion of a package proceeds as follows.

1. Every module's pattern-macro declarations are taken out (§13.5.1).
2. For each module, U(M) is computed (§13.6.1).
3. The **pending** calls are all calls of all modules (§13.4.1), in module
   order and, in a module, in the order written.
4. A **round** runs each pending call in turn (with its nested calls,
   §13.7.3). A call that answers or fails is done; one that waits stays
   pending.
5. If no call is pending, stop. If the round added no new name to Σ and no
   new pattern macro, the package is **settled**: from then on a `lookup`
   of an undefined name answers `Nothing` and a macro not in scope is an
   error. Go to 4.

Then every done call is spliced (§13.7.2). Module order is the order the
driver lists the package's modules in (unspecified, §5).

$$
\dfrac{\Omega_i = (\Sigma_i, P_i, \mathit{settled}_i) \qquad \text{round}(\Omega_i, \mathit{pending}_i) = (\Omega_{i+1}, \mathit{pending}_{i+1}) \qquad \mathit{pending}_{i+1} \neq \varepsilon}
      {\mathit{settled}_{i+1} = \mathit{settled}_i \vee (|\Sigma_{i+1}| = |\Sigma_i| \wedge |P_{i+1}| = |P_i|)}
\;\textsf{(M-Round)}
$$

Expansion terminates: each round either completes a call, grows Σ or P
(each bounded by the budgets of §13.7.5), or settles; after settling no
call waits.

**Fresh names.** `fresh s` answers `s'k` with k counted from 0 for each
compilation of the package, in the order calls are answered. A conforming
program must not depend on the numbers, only on their being distinct
within the package's macro expansion. **[D-13.16]** Derives number their
fresh names from 0 too, separately, so a macro's and a derive's fresh name
can be the same.

### 13.7.5 Budgets

Every compile-time run is bounded. The limits are:

| What | Limit | Unit | Override |
| --- | --- | --- | --- |
| one run of a macro (procedural or pattern) | 2 · 10^8 = 200,000,000 | steps of the reference machine (§12) | none **[D-13.1]** |
| one run of a derive | 2 · 10^9 = 2,000,000,000 | steps | none |
| memory of one run (Linux) | 2 GiB over the process's resident size at its start, checked every 65,536 steps | bytes | none |
| nesting of expansions | 64 | depth | none |
| macro calls per package | 1,000 | runs, every run counted: nested calls, and each re-run of a call set aside | `IDYLL_MACRO_CALLS` **[D-13.17]** |
| tokens per package | 200,000 | tokens given (all tokens of each call, name, `!`, brackets and virtual tokens) plus tokens written (one per token tree, two per `Group`'s brackets plus its contents, the trees of a `Laid`'s items, and the whitespace-separated words of a `Code`, at least one) | `IDYLL_MACRO_TOKENS` **[D-13.17]** |
| tokens given to one call | 8,000 | tokens given, counted as above, checked before the call's program is compiled | none **[D-13.24]** |

A run over its steps is an error at the call: "m! did not finish: it took
more than 200000000 steps" (for a derive, "@derive(D) did not finish …").
When a package's calls or tokens are spent, the error "expanding m! made
more than N macro calls" (or "was given and wrote more than N tokens", or
"gave one call more than N tokens") is reported **once**, at the call written
in the package whose expansion spent the last of it, and every call after
that expands to nothing. So does every call after one that ran out of steps
or memory, each of which might take as long in turn; the error is then that
call's alone. Derives likewise: after one that ran out, no other of its
package is run. **[D-13.24]**

An editor may run less than a build does while an answer is waited for. What
it has not run it must say at the call, as a warning, and it must not report
as an error what may only follow from that.

**Note.** The call and token budgets are what stop a macro whose answer
calls it twice (2^64 calls within depth 64) or doubles its input; before
they were added such a file hung the compiler and the editor (audit
finding FZ-3, now fixed).

### 13.7.6 Hygiene and name capture

Expansion is **unhygienic**: what a macro writes is text in the call's
place, and every name in it is resolved where the call is, by §5, as if
the caller had written it. In particular:

1. **A binder the macro writes captures the caller's names.** If a macro
   writes `let tmp = $a in …` and the caller passes a term that mentions
   its own `tmp`, that mention refers to the macro's binder.
2. **The caller's names capture the macro's free names.** A name a macro
   writes unqualified (`map`) means whatever it means at the call. A macro
   must refer to its own helpers by their full path from a package root
   (`Lingua.Lang.columnAt`), which no `use` can shadow, and must name the
   definitions it introduces with `fresh`.
3. A name the macro writes must be resolvable at the call: a path to a
   module of a package the *calling* package depends on.

**Note.** Hygiene by marks, as in Lean 4 (each made-up name bound only
within its expansion), is planned and not built. A conforming
implementation of this version must not add it: programs rely on rule 1
(e.g. a macro that declares `get_answer` for the caller to call).

### 13.7.7 Errors and where they are reported

| Error | Where |
| --- | --- |
| no macro n in scope (after settling) | the call |
| n! could not be run (n is not a macro function) | the call; the help says the type wanted |
| unbalanced bracket in the input | the bracket |
| `fail` / `Fail` | the call |
| `failAt l` | l, and the call |
| warning (`warn`) | the call (a warning, not an error) |
| out of steps, memory, or stuck | the call |
| nested deeper than 64 | the call (the innermost one) |
| budget of calls or tokens | the call written in the package (once) |
| the answer is not lexically Idyll | the call ("it wrote <expanded …>") |
| the answer does not parse | in the expansion file, at parse time (§4) |
| passed-through code that does not check | where the caller wrote it |
| made-up code that does not check | in the expansion file |
| a pattern macro: no rule matches; a malformed rule; `$x` outside its repetition | the call, or the rule's token |
| `macro m where` malformed; declared twice; `@cfg` on it | the declaration |

`idyll fmt` keeps every call, and every pattern macro's declaration,
exactly as written (the formatter cannot expand a call); this is the
formatter's specification, not this chapter's, and is recorded here only
because it constrains the call syntax.

## 13.8 Derives

### 13.8.1 `@derive`

```
deriveAttr ::= '@' 'derive' '(' deriveName (',' deriveName)* ')'
deriveName ::= UPPER_IDENT | QUAL_UPPER        -- Reflect, Std.Macro.Reflect
```

`@derive` may stand on a `data` declaration or a `record` (not a trait);
anywhere else it is an error ("@derive goes on a data type"), and a second
`@derive` on one item is an error ("this attribute is given twice"). Each
name is either one of the **built-in derives** — `Display`, `Debug`,
`PartialEq`, `PartialOrd` — written by the parser (§13.8.8), in scope
everywhere, or the name of a **derive written in Idyll**.

### 13.8.2 Derives written in Idyll

A derive is a function of type

    Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab

whose signature carries `@derive_macro(Name)`:

```idris
@pub
@derive_macro(Lexer)
deriveLexer : Data -> List Decl ! Elab
```

* `@derive_macro` goes on a function's signature only; anywhere else it is
  an error. Its name may not be one of the built-in derives ("Debug is a
  derive of the compiler's own"). Its type is not checked at the
  declaration, only where the derive is used.
* **Namespace.** Derive names are bound in a namespace of their own (§5):
  a derive may share its name with a type or trait (`Reflect` is both the
  trait and its derive), and one `use` brings every meaning of the name.
  `use M`, `use M.*`, `use M.Name` and `use M (Name)` bring the derive;
  `@pub use` gives it on; `@derive(P.M.Name)`, by path, needs no `use`.
  Importing the *function* (`use Scythe.Derive (deriveLexer)`) brings a
  function and no derive.
* **Visibility.** A derive is as visible as its function (§5).
* **Staging.** A derive must come from a package the current one depends on
  (Std included). A derive of the package's own is an error at the
  `@derive` ("the derive D is defined in this package").
* **Std.** Std has one derive written in Idyll: `Std.Macro.Reflect`
  (§13.6.3).

### 13.8.3 What a derive is given

A derive is given the declaration **as parsed** (after `@cfg`s, before
renaming), reflected as `Std.Elab.Data` (lib/Std/src/Elab.idl):

```idris
data Data = Data (List Attr) Visibility String (List Param) (List Ctor)
data Ctor = Ctor (List Attr) String (List Term) | Sig (List Attr) String Term
data Param = Param String (Maybe Term)
data Attr = Attr String (List Lit)
data Lit = Unit | Int Int | Bool Bool | Str String | Char Char
data Visibility = Private | Super | Package | Public
```

with `Term`, `Name` (`Local String | Global (List String)`) and `Icit` as in
Elab.idl. The reflection is:

* the type's attributes and each constructor's are those the compiler does
  not read itself (all but `@cfg`, `@pub`, `@derive` and the other
  attributes of §4), with their literal arguments. A non-literal or a
  float argument is an error at the attribute ("a derive's attributes take
  strings, characters, whole numbers and True or False"). Attributes the
  compiler does not read are allowed on a data type and its constructors
  **only** when the type has a derive written in Idyll; otherwise each is an
  error ("@token is not an attribute Idyll reads"). `@allow(..)` is the
  linter's and is never given to a derive;
* the visibility the type was declared with;
* each parameter with its kind if written;
* each constructor, in order, in the form written: its fields as terms, or
  its type;
* terms: `Type` as `Universe`, a name as `Var (Local x)`, a literal of
  `Lit`'s kinds as `Lit`, Π-types with binder, plicity, grade and both
  sides as `Pi`, a lambda without a grade or box binder as `Lam`, `App`,
  `ImplicitApp`, `Ann`, `_` as `Hole`, `[e]` as `Boxed`, `∞` as `Inf`,
  `r..s` as `Range`, `a ! e` as `Eff`, rows as `Row`, `#[…]` as `Array`;
  **every other term as `Raw` of its source text** (records, `let`, `case`,
  `if`, sequence literals, handlers, floats, tuples — a tuple type `(a, b)`
  among them, given as its text).

### 13.8.4 Running a derive

For each data type with derives written in Idyll, for each such derive in
the order written, then for each module written inside the module:

1. the derive's name is resolved as the renamer resolves names (§5), in the
   module's scope, in the derive namespace (errors: §13.8.7);
2. the program

       Std.Elab.runDerive Derive'.run (⟦d⟧) k

   is checked against the package's direct dependencies and a package
   `Derive'` (a name no package can have) that gives one name, `run`, the
   derive's function; if it does not check, an error at the `@derive`
   ("@derive(D) could not run f: …", saying f should be a
   `Std.Elab.Data -> List Std.Elab.Decl ! Std.Elab.Elab`);
3. it is linked and run on the reference machine, under the derive budget
   (2 · 10^9 steps, §13.7.5);
4. its value, `Result Failure (List String, String, Int)`, is read back:
   `Ok (warnings, source, k′)` or `Err (Failure at why)`.

`runDerive` handles `Elab`:

```idris
effect Elab where
  fail   : {a : Type} -> String -> a            -- at the @derive
  failAt : {a : Type} -> String -> String -> a  -- at the constructor named (or the type)
  warn   : String -> ()
  fresh  : String -> String                     -- s'k, k counted per package
```

and renders the answer with `Std.Elab.render`: each declaration in turn,
separated by a blank line; every term parenthesised; every `Global` name
as its full path joined with `.`; operator names in parentheses; a
`Source` declaration as its text; `@pub(pkg)`/`@pub(super)` from a
`Visibility`.

### 13.8.5 Adding what a derive wrote

The source is lexed, laid out and parsed (with the package's fixities and
the module's configuration, so its `@cfg`s are evaluated) as a file of its
own, `<derived D for T>`. Its declarations are added to the module of T,
after T, as if written there; renaming and checking then see one module
and hold them to every rule hand-written code is held to (grades, effects,
visibility), with one exception: **[D-13.18]** the instances a derive
writes are taken to terminate and are not judged by the termination
checker (§7), as the built-in derives' instances are.

What a derive writes may contain data types, effects, definitions, `use`s,
instances, tests, modules (whose derives are then run in turn), and any
other declaration; it may not contain a final expression ("a derive wrote
an expression; it may only write declarations").

**Instance names.** An instance with no name of its own — every instance a
derive or a built-in derive writes — is called, where a name is needed
(the symbols a runtime is given, §14), `#instance@T-A₁-…-Aₙ`: T the trait's
full path, `Package[@version]/Module.Name`, and each Aᵢ an argument of the
instance head written the same way (a built-in type bare, `Int`; an
argument that is not a name or an application in parentheses; a path that
ends in an operator in parentheses; the head's own variables `_0`, `_1`, …
in order of appearance). E.g. `#instance@Std/Macro.Reflect-App/Token`. So
two such instances have the same name only if they are of one trait for
one type, which §11 refuses; types of one module may share a derive.

### 13.8.6 Hygiene of derives

What a derive writes is spliced into the user's module and resolved there,
as a macro's answer is (§13.7.6):

* A reference written `Global ["P", "M", "x"]` is rendered `P.M.x`, which
  resolves from the root of the package P whatever the module has imported.
  P must be a package the *user's* package depends on directly.
  **[D-13.19]** A module of the user's package whose name is P captures such
  a path.
* Definitions a user is meant to call are `Local`, named by convention from
  the type's name; helpers are named with `fresh` (`go'0`, `go'1`, …), which
  no other derive's output in the package has (but see [D-13.16]).

### 13.8.7 Errors

| Error | Where |
| --- | --- |
| no derive D in scope (with the `use` that would bring one, if a dependency has one) | the `@derive` name |
| two derives D in scope; D private to its module; D the package's own | the `@derive` name |
| the declaration cannot be given (an attribute's argument) | the attribute |
| the derive's function has another type | the `@derive` name |
| `fail why` | the `@derive`: "derive D: why" |
| `failAt c why` | constructor c (or the type, if c is its name), and the `@derive` |
| out of steps, memory, or stuck | the `@derive` |
| not a derive's answer | the `@derive` |
| what it wrote does not lex or parse | in `<derived D for T>`, and the `@derive` |
| what it wrote does not check | in `<derived D for T>` |
| `@derive_macro` misplaced, or with a built-in name | the attribute |

### 13.8.8 Built-in derives

The parser writes, for `@derive(B)` with B built in, one instance of the
trait `B` for the data type (or record), each of the type's parameters
given the same trait as an auto argument (§11):

* `Display`: a constructor without fields as its name; with fields as
  `C(f₁, …, fₙ)`, each field by `display`;
* `Debug`: the value as its literal is written: a constructor without
  fields as its name; with fields as `C a₁ … aₙ`, each field by
  `Std.Debug.debugArg (debug fᵢ)`, which puts it in parentheses where its
  text has a space outside brackets and quotes, as an application has
  (`Just (Ok 3)`, but `Just #[1, 2]`, `Just "a b"`); a record's constructor
  as `R { f₁ = v₁, …, fₙ = vₙ }`, each field by `debug` (so strings are
  quoted);
* `PartialEq`: equal exactly when the constructors are the same and their
  fields are equal, left to right;
* `PartialOrd`: ordered by constructor in the order declared, then by the
  fields, left to right.

A record with a derive is derived as the data type of its constructor
(`Display` writes it `R(v₁, …, vₙ)`).
These instances are taken to terminate. **Note.** They are to move to Std
as derives written in Idyll once compile-time evaluation is fast enough.

## 13.9 Lingua (informative)

This section is informative: Lingua is a library, not part of the language.
It is the largest user of the macro layer and fixes how most programs meet
it.

[Lingua](https://github.com/idyll-org/Lingua) offers the procedural macros
`syntax!`, `lang!`, `pass!`, `format!`, `database!`, `cli!`, `make!`,
`repl!`, `lsp!`, `dap!` and `mcp!`, all called in item position with
braces, and imported by name from the package root:

```idris
use Lingua (syntax, lang, pass)

syntax! { pub Mini  lexer Token  tokens { … }  grammar { … } }
lang!   { pub Surface from Mini }
pass!   { pub lower : Surface -> Core  | Add { lhs, rhs } -> … }
```

* `syntax!` reads an ungrammar with a token table and precedences, and
  writes a parser, a lossless tree and typed accessors named after the
  grammar (`parseMini`, `MiniTree`, …).
* `lang!` declares a language read off a grammar or as changes to another,
  with a pattern macro per production (`coreExprPrim!{op, args}`).
* `pass!` writes the cases that change something between two languages.
* the others write a query database, a formatter, a command line, a build,
  an editor's server, a REPL, a debugger and agent tools.

As users see it, this is the whole interface. Lingua's own modules
(`Lingua.Internal.*`) are what the macros are made of and what their
answers call; they are reached only through the names the root re-exports
(`@pub use Lingua.Internal.Macros (syntax, lang, pass)` and so on), and
change without notice.

`syntax!` and `lang!` leave each language they declare as a compile-time
binding under its name (`defineAs`, §13.6.3); `lang!`, `pass!` and
`format!` read the languages they name back (`lookupAs`). Hence the calls
of a Lingua compiler may be written in any order, and in any modules of the
package.

## Sources

* Rust compiler: `compiler/idyllic/src/macros.rs` (calls, reflection,
  rendering, rounds, budgets), `compiler/idyllic/src/derive.rs`,
  `compiler/idyllic/src/pipeline.rs` (`front`: the order of phases),
  `compiler/idyllic-parser/src/cfg.rs`, `compiler/idyllic-parser/src/lib.rs`
  (`attributed`, `cfg_attr`, `ctor_attrs`, `cfg_holds`, the left-out rule,
  `BUILTIN_DERIVES`, `derived`), `compiler/idyllic-rename/src/lib.rs`
  (`include_str`, `include_root`, `read_embedded`, `embedded_digest`,
  `find_derives`, `DERIVE`), `compiler/idyllic-typecheck/src/instance_names.rs`,
  `idyll-eval/src/lib.rs` (steps, `WATCHED_EVERY`).
* Tests: `compiler/idyllic/tests/macros.rs`, `derives.rs`, `cfg.rs`,
  `embed.rs`, `instance_names.rs`, `tests/lingua/TinySyntax`.
* IdyllBoot: `IdyllBoot/src/Macros.idl`, `Derives.idl`, `Cfg.idl`,
  `Items.idl` (`buildFrom`), `Rename.idl` (`includeStr`, `includeRoot`),
  `IdyllBoot/README.md` (*Macros*, *Derives*, the `@cfg` and `includeStr`
  paragraphs).
* Standard library: `lib/Std/src/Macro.idl` (`TokenTree`, `Expand`,
  `Datum`, `Reflect`, `quote`, `expanding`, `ran`, `rules` and the matcher),
  `lib/Std/src/Elab.idl` (`Data`, `Elab`, `runDerive`, `render`).
* Docs: `docs/MACROS.md`, `docs/ELAB.md`, `TUTORIAL.md` (*Embedding a file*,
  *Conditional compilation*, *Macros*).
* Lingua: `IdyllBoot/vendor/Lingua` (`src/Lib.idl`, `README.md`,
  `src/Internal/Macros.idl`); the Lingua port notes (task notes, read as
  notes only).
* Audit: fuzz finding FZ-3 (macro expansion exponential), verified fixed by
  the budgets of §13.7.5 and `tests/macros.rs`'s two budget tests.
* Behaviour checked with the built driver on the programs of
  `conformance/13-macros/`.
