# 6. Core

**Status: draft.**

Every Idyll program elaborates (§11) to a term of **Core**, a dependently
typed λ-calculus with universes, graded binders (§8), effect rows (§9),
inductive families, codata and handlers. The meaning of a surface program is
the meaning of the Core it elaborates to: chapter 7 (with §8–§10) says which
Core terms are well typed, and chapter 12 says what they compute.

This chapter fixes the abstract syntax of Core (§6.2–§6.4), its binding
structure and substitution (§6.5), the values and neutral terms conversion
works with (§6.6), the signature of global declarations every term is read
against (§6.7), and when a signature is well formed: universes of data types
(§6.8) and strict positivity (§6.9).

## 6.1 Overview and conformance

**6.1.1 What Core is for.** Core is the interface between elaboration and
everything after it: the type checker's conversion test (§7.5), the
termination checker (§7.10), erasure (§7.13) and lowering to Cut (§14) all
take Core. A conforming implementation need not represent Core as this
chapter does, but it must accept exactly the programs whose elaborated Core
is well typed by chapters 7–10, and it must compute what chapter 12 says of
that Core.

**6.1.2 Core is not re-checked.** Neither the Rust compiler nor IdyllBoot
has a separate checker for Core: the typing rules of chapter 7 are a
declarative system that elaboration (§11) is required to respect, and that
the implementations enforce only by construction, while elaborating. Core
lambdas carry no domain annotation (§6.3.6), so a Core term alone does not
in general determine its typing derivation.

**Note.** The `Typer` of the Rust compiler
(`compiler/idyllic-typecheck/src/typer.rs`) recomputes types of elaborated
terms, but only to choose run-time representations for lowering; it reports
no type errors.

**6.1.3 Implementations.** The Rust compiler's Core is the type `Core` of
`compiler/idyllic-typecheck/src/core.rs`; IdyllBoot's is the data type
`Core` of `IdyllBoot/src/Core.idl`, a port of it constructor for
constructor. Their differences are in §6.3.15 [D-6.1].

## 6.2 Notation

**6.2.1 Metavariables of the presentation.**

| Symbol | Ranges over |
| --- | --- |
| `x, y, z` | variables |
| `M, N, P, A, B, C, T` | Core terms (by convention `A, B, C, T` are terms used as types) |
| `ℓ, k` | universe levels, natural numbers `0, 1, 2, …` |
| `r, s, q` | grade terms (§8) |
| `ε, φ` | effect rows (§9) |
| `D` | data type constants; `E` effect constants; `K` codata type constants |
| `c` | constructor constants; `d` destructor constants; `op` operation constants |
| `f, g` | recursive-definition constants |
| `κ` | any constant (§6.3.5) |
| `?m` | metavariables |
| `ℓit` | literals (§6.3.3) |
| `p` | primitive operations (§6.3.4) |

`x̄` is a sequence `x₁ … xₙ`; `M N̄` is `M N₁ … Nₙ`; `|x̄|` is its length.
`Δ` ranges over telescopes `(x₁ :^{r₁} A₁) … (xₙ :^{rₙ} Aₙ)`, each `Aᵢ` in
scope of `x₁ … xᵢ₋₁`.

**6.2.2 Named and nameless syntax.** This specification writes Core with
named variables, identified up to α-equivalence (§6.5.1). The
implementations use **de Bruijn indices** in terms and **de Bruijn levels**
in values:

- In a term under binders `x₀ … xₙ₋₁` (`x₀` outermost), the variable `xᵢ`
  is written `Var(n − 1 − i)`: index `0` is the innermost binder.
- In a value of a context of length `n`, the same variable is the level
  `i`: level `0` is the outermost binder.
- Reading a value back at context length `n` turns level `i` into index
  `n − 1 − i` (`quote`, `compiler/idyllic-typecheck/src/eval.rs`).

Every binder carries a *name hint* for printing; hints never matter to
equality (§6.5.1). The binder of the variables of a `case` alternative binds
them left to right, the last innermost (§6.3.10).

**6.2.3 Constants are named by uniques.** A constant (§6.3.5) is
identified by the *unique* the renamer gave its declaration (§5), a natural
number, not by its name; it carries its name for printing only. Two
constants are the same exactly when their uniques are.

## 6.3 Abstract syntax

The grammar below is the abstract syntax of Core, in the EBNF of §1.4 read
as a tree grammar (no precedence or concrete tokens are implied). Brackets
`⟦ … ⟧` mark optional printing-only hints.

```
term ::= universe | prim_type | literal | primitive
       | variable | constant | meta
       | pi | lambda | application
       | box_type | box_intro | unbox
       | let
       | grade_term
       | case
       | note
       | computation_type | row | handle
       | cocase | projection
       | error

universe        ::= 'Type' LEVEL                      (* LEVEL a natural number *)
prim_type       ::= BUILTIN                           (* §6.3.2 *)
literal         ::= LIT                               (* §6.3.3 *)
primitive       ::= PRIM                              (* §6.3.4 *)
variable        ::= x
constant        ::= κ                                 (* §6.3.5 *)
meta            ::= '?' m
pi              ::= '(' x ':' icit grade grade term ')' '→' term
lambda          ::= 'λ' x '.' term
application     ::= term term
box_type        ::= term '[' term ']'                 (* grade, then type *)
box_intro       ::= '[' term ']'
unbox           ::= 'unbox' term
let             ::= 'let' x '=' term 'in' term
grade_term      ::= GRADE_CONST | term '+' term | term '·' term | term '..' term
case            ::= 'case' term 'of' '{' alternative* '}'
alternative     ::= head x* '→' term
head            ::= c | 'True' | 'False'
note            ::= '⟨' NOTE '⟩' term
computation_type ::= term '!' term
row             ::= '{' term* '|' term* '}'           (* effects, then row variables *)
handle          ::= 'handle' term 'with' '{' 'return' term (';' op_clause)* '}'
op_clause       ::= op '[' NAT ']' term               (* operation, erased count, body *)
cocase          ::= 'cocase' '{' (d '→' term)* '}'
projection      ::= term '.' d
error           ::= '⊥err'
icit            ::= 'explicit' | 'implicit' | 'auto'
```

Each form is described below, with the constructor of `core.rs` and of
`Core.idl` it is.

**6.3.1 Universes.** `Type ℓ` for a natural number `ℓ` (`Core::Type(ℓ)`;
`Core.Universe ℓ`). `Type` abbreviates `Type 0`. Levels are literal natural
numbers: there are no level variables and no universe polymorphism. A
universe level that is not a literal is refused when the surface is
elaborated (§11).

**6.3.2 Primitive types.** `Core::LitTy(b)` for one of the seventeen
builtins, which are, with their uniques (the same in both implementations):

| Unique | Builtin | Is |
| --- | --- | --- |
| 0 | `Unit`, written `()` | the unit type |
| 1 | `Int` | 64-bit two's-complement integers, wrapping |
| 2 | `Bool` | booleans |
| 3 | `String` | immutable strings |
| 4 | `Grade` | grades (§8) |
| 5 | `Effect` | effect rows (§9) |
| 6 | `Div` | the effect of possibly not terminating (§9); a term of type `Effect`, not a type |
| 7 | `Char` | Unicode scalar values |
| 8–14 | `Int8`, `Int16`, `Int32`, `UInt8`, `UInt16`, `UInt32`, `UInt64` | sized integers, wrapping at their width |
| 15 | `Float` | IEEE 754 binary64 |
| 16 | `Float32` | IEEE 754 binary32 |

**6.3.3 Literals.** `Core::Lit(ℓit)` where `ℓit` is one of: `()`; an
`Int` `n` with `−2⁶³ ≤ n < 2⁶³`; `True`, `False`; a string; a character; a
`Float` given by its 64 IEEE bits; a `Float32` by its 32 bits; and a
*word* `(w, b)`, the bits `b` of an integer at the sized type of width and
signedness `w`. The type of a literal is its builtin (§7.3.3). Two
literals are equal when they are the same constructor with the same
contents; floating-point literals are compared **by their bits**, so
`0.0` and `−0.0` differ and a NaN equals the same NaN.

**6.3.4 Primitive operations.** `Core::Prim(p)`, unapplied, for the eight
primitives, which have the uniques `17 + i` for `i` their place in this
table, from `0` (`Prim::unique`; `primUnique` in IdyllBoot):

| Primitive | Written | Type (§7.3.4) |
| --- | --- | --- |
| `IntAdd` | `+` | `Int → Int → Int` |
| `IntMul` | `*` | `Int → Int → Int` |
| `IntSub` | `-` | `Int → Int → Int` |
| `IntDiv` | `/` | `Int → Int → Int`, rounding toward zero |
| `IntMod` | `%` | `Int → Int → Int`, the sign of the dividend |
| `IntLt` | `<` | `Int → Int → Bool` |
| `IntEq` | `==` | `Int → Int → Bool` |
| `StrAppend` | `++` | `String → String → String` |

Arguments arrive by application. Every other built-in operation is a
*native* (§6.7.7), a constant.

**6.3.5 Variables, constants and metavariables.**

- `Core::Var(i, x)`: a variable bound by an enclosing binder or by the
  context (§6.2.2).
- `Core::Opaque(u, name)`: the **constant** with unique `u`. Constants are
  exactly: data types, constructors, codata types, destructors, effects,
  operations, natives, and recursive definitions (§6.7). A constant needs
  no slot of the context: every use of it denotes the same declaration of
  the signature. (The name `Opaque` is historical: whether a recursive
  definition unfolds is a property of the signature, §6.7.4, not of the
  term.)
- `Core::Meta(m)`: a metavariable. Metavariables are *closed*: a meta made
  in a context `Γ` is applied, in the term, to the variables of `Γ`
  (§7.14). A well-formed program's Core contains only solved metavariables,
  each standing for its solution (§7.14).

**6.3.6 Functions.**

- `Core::Pi { name x, icit, grade r, in_type q, dom A, cod B }`, written
  `(x :^{r,q}_{icit} A) → B`: the dependent function type. `icit` is
  `explicit`, `implicit` or `auto` (§11 says how each is elaborated); `r`
  is how many times a function of this type uses its argument and `q` how
  many times `B` mentions `x` (both grade terms, §8). `B` is in scope of
  `x`; it may be a computation type `B′ ! ε` (§6.3.11). When `x` does not
  occur in `B` the type is written `A →^{r} B`; the grades are omitted
  when they are the defaults of §8.
- `Core::Lam(x, M)`, written `λx. M`: a function. A Core lambda carries no
  domain and no icit: by the time a term is Core every argument is
  explicit in it (an implicit argument is an ordinary application).
- `Core::App(M, N)`, written `M N`: application, left associative.

**6.3.7 Boxes.** `Core::BoxTy(r, A)`, written `A [r]`, the graded
modality; `Core::BoxIntro(M)`, written `[M]`, promotion; and
`Core::Unbox(M)`, its eliminator (the surface `let [x] = e in b`
elaborates to `let x = unbox e in b`). Their typing is §8's.

**6.3.8 Let.** `Core::Let(x, N, M)`, written `let x = N in M`: a
non-recursive local definition; `x` is bound in `M` only. A `let` is a
real binder of Core (unlike in a calculus where `let` is sugar for a
β-redex): the typing of §7.4 lets `M`'s type depend on `x`'s value.

**6.3.9 Grade terms.** `Core::GradeLit(g)` a constant grade, and
`Core::GradeAdd`, `Core::GradeMul`, `Core::GradeRange` for `r + s`,
`r · s` and `r .. s` between grade terms that are not constants. Grades are
terms of type `Grade` (§7.3.2), so a grade may also be any other term of
that type: a variable, a metavariable. Their algebra is §8's.

**6.3.10 Case.** `Core::Case(M, alts)`, written
`case M of { h₁ x̄₁ → N₁; …; hₙ x̄ₙ → Nₙ }`. Each alternative
(`CaseAlt`) has

- a **head**: a constructor `c` (`Head::Con(u)`, by unique), or one of the
  two `Bool` literals (`Head::Bool(b)`);
- one variable for **each argument of the constructor**, its implicit
  arguments (the data type's parameters among them) as well as its fields,
  in order, the last innermost; a `Bool` head binds none;
- a body, in scope of those variables.

A `case` may have no alternatives (`case M of {}`): it eliminates a value
of a type no constructor can build (§7.7.5). The order of the
alternatives does not matter to the meaning; implementations keep the
order of the data type's constructors. Literal patterns of other types
are elaborated to `case`s on `Bool` tests (§7.8.6).

**6.3.11 Effects.** Their typing and meaning are §9's.

- `Core::Comp(B, ε)`, written `B ! ε`: the type of a computation giving a
  `B` with the effects in the row `ε`.
- `Core::Row(ē, ρ̄)`, written `{e₁, …, eₙ | ρ₁, …, ρₖ}`: an effect row,
  its effects and then the row variables standing for more.
- `Core::Handle(M, R, clauses)`: `handle M with { return R; op₁ …; … }`,
  the handled body, the return clause (a lambda) and one clause per
  operation of the handled effect, in the effect's order. A clause
  (`OpClause`) names its operation by unique, says how many of the
  operation's implicit arguments are *erased* (never passed), and has a
  body that is a lambda for each of the operation's implicit arguments,
  then for the argument, then for the resumption.

**6.3.12 Codata.**

- `Core::Cocase(methods)`, written `cocase { d₁ → M₁; …; dₙ → Mₙ }`: a
  value of a codata type, one *method* per destructor in declaration
  order. A method binds nothing: one whose destructor takes arguments is a
  lambda. Nothing in a `cocase` is computed until a destructor observes it
  (§12).
- `Core::Proj(M, d)`, written `M.d`: the destructor `d` observing `M`. The
  codata type's parameters are not part of the term (`M`'s type gives
  them). A destructor is also a constant, `d`, which applied to the
  codata type's parameters and then to a value is that projection
  (§7.5.3, `Eq-Dtor`).

**6.3.13 Notes.** `Core::Runtime(n, M)`, written `⟨n⟩ M`, is `M` with a
note for later passes. **A note never changes the meaning or the type of
a term**: `⟨n⟩ M` is typed as `M` (`T-Note`, §7.3.6) and converts with
`M` (`Eq-Note`, §7.5.2). The notes are:

| Note | On | Says |
| --- | --- | --- |
| `Erased` | an argument for a grade-`0` parameter, the contents of a grade-`0` box | never computed at run time (§7.13) |
| `Binds(g?, A?)` | a lambda or an `unbox` | the grade (if a constant) and the type of the variable it binds, for lowering |
| `Forced` | a `case` on an erased scrutinee whose type leaves at most one constructor | take the only alternative, or none, without evaluating the scrutinee (§7.7.4) |
| `Goal(name)` | a goal `?name` (§11) | its body is `⊥err`; reaching it at run time stops the program |
| `Has(A)` | a `case` whose alternatives' types differ | the type of the whole `case` (§7.7.3) |
| `At(place)` | any term, in a program built for debugging | where it was written |

**6.3.14 Error.** `Core::Error`, written `⊥err`, stands in for a subterm
that failed to elaborate. A program with an error is refused (§1); `⊥err`
is in Core only so that one error does not cascade. It is also the body of
a `Goal` note. It has every type (§7.3.7) and converts with everything
(§7.5.6); no conforming program that is run contains it except under a
`Goal` note.

**6.3.15 The two implementations' Core** [D-6.1]. IdyllBoot's `Core`
(`IdyllBoot/src/Core.idl`) has the same constructors (`Universe` for
`Type`), but its `Note` lacks `At` (IdyllBoot does not build for the
debugger) and has `Shared i`, which only its termination checker makes,
marking a read-back part shared between bodies. IdyllBoot's values also
have a value `Unsup` the Rust compiler's lack: what IdyllBoot cannot work
with, which makes the program "unsupported" rather than ill-typed.

## 6.4 Abbreviations

| Written | Stands for |
| --- | --- |
| `Type` | `Type 0` |
| `A → B` | `(x :^{r,q} A) → B` with `x` not free in `B` and default grades (§8) |
| `{x : A} → B` | `(x :^{r,q}_{implicit} A) → B`; an implicit binder's subject grade defaults to `0` (§8) |
| `B ! {}` | `B`: a computation type with the empty row *is* its value type (§7.5.4) |
| `M N̄` | `(… (M N₁) …) Nₙ` |
| `λx̄. M` | `λx₁. … λxₙ. M` |

## 6.5 Binding, equality and substitution

**6.5.1 Free variables and α-equivalence.** The binders of Core are
`Pi` (binding `x` in its codomain only; the grades and the domain are
outside), `λ`, `let` (in its body only), and each `case` alternative
(binding its variables in its body). `fv(M)` is defined as usual;
constants and metavariables are not variables. Terms that differ only in
the names of bound variables (equivalently, whose de Bruijn forms are
equal) are the same term.

Syntactic equality of Core (`PartialEq for Core`, `C.same` in IdyllBoot)
is α-equivalence, ignoring in addition every name hint (of binders,
constants, constructors and destructors in alternatives and methods, and
of operations), and ignoring `At` notes. It does **not** ignore other
notes. This syntactic equality is not conversion (§7.5); it is what
implementations use to compare two read-back terms.

**6.5.2 Substitution.** `M[N/x]` is capture-avoiding substitution of `N`
for the free occurrences of `x` in `M`; `M[N̄/x̄]` is simultaneous
substitution. In the nameless representation, substituting under `k`
binders shifts the free indices of `N` by `k`. Substitution goes into
every subterm, including grades, rows, the types held by `Binds` and `Has`
notes, `Pi` grades and domains, and `case` alternatives. Metavariables are
closed (§6.3.5), so substitution never needs to go into a metavariable's
solution.

**6.5.3 Implementations substitute by evaluation.** Neither
implementation substitutes into terms directly: a term is evaluated in an
environment that gives each variable a value (§6.6), and a value is read
back into a term when one is needed (`quote`). The two agree with §6.5.2:
reading back `eval(ρ[x ↦ ⟦N⟧], M)` gives a term convertible with
`M[N/x]` (§7.5).

## 6.6 Values, neutral terms and normal forms

Conversion (§7.5) is decided by **normalisation by evaluation**: a term is
evaluated to a *value* in the semantic domain below, and values are
compared, or read back to terms. This section defines the domain; §7.5
defines the equality it decides.

**6.6.1 Neutral terms.** A *neutral* term is one whose computation is
stuck on something unknown: a **head** and a **spine** of eliminations
waiting on it.

```
neutral ::= head elim*
head    ::= x                                  (* a variable without a value *)
          | ?m                                 (* an unsolved metavariable *)
          | κ                                  (* a constant that does not unfold here *)
          | p M̄                                (* a saturated primitive with an argument not a literal *)
elim    ::= M                                  (* applied to an argument *)
          | 'unbox'
          | 'case' '{' alternative* '}'        (* scrutinised; the alternatives with their environment *)
          | '.' d                              (* observed by a destructor *)
```

A primitive applied to fewer arguments than its arity, or to its arity
with a non-literal argument, is stuck (`Value::Prim`); a `case` or other
elimination waiting on a stuck saturated primitive is `Value::Stuck`.

**6.6.2 Values.** The values (`Value`, `compiler/idyllic-typecheck/src/value.rs`;
`IdyllBoot/src/Value.idl`) are:

```
value ::= 'Type' ℓ | BUILTIN | LIT
        | 'Π' x ':' icit value value value '.' closure     (* grade, in_type, domain, codomain *)
        | 'λ' x '.' closure
        | value '[' value ']' | '[' value ']'
        | neutral
        | grade_nf                                          (* §8: a polynomial over atoms *)
        | value '..' value                                  (* a range whose ends are not constants *)
        | nat_nf                                            (* §6.6.4 *)
        | value '!' value                                   (* a non-empty row *)
        | row_nf                                            (* §6.6.5 *)
        | 'cocase' env methods
        | 'handle' env term                                 (* inert: see below *)
        | '⊥err'
closure ::= env term
```

A *closure* is a term together with the environment of values for its
free variables. A function, a `Pi`'s codomain and a `cocase`'s methods are
closures: their bodies are evaluated only when applied or observed. A
`handle` evaluates to an inert value holding its term: a handled
computation never runs during type checking (§9).

**6.6.3 Normal forms.** A term is in *normal form* when it is the
read-back of a value: no β-, ι-, ζ- or δ-redex (§7.5.3) remains outside a
neutral's head, and every subterm under a binder is itself normal. Normal
forms of grades, rows and natural numbers are the canonical sums of
§6.6.4–§6.6.5 and §8.

**6.6.4 Natural numbers.** A data type is **of natural numbers** when it
has no parameters and no indices, exactly two constructors, one with no
fields (its *zero*) and one whose only field is the type itself (its
*successor*), and no implicit arguments. A definition is **its addition**
when its case tree (as elaborated, §7.8) maps zero and `m` to `m` and a
successor of `n` and `m` to the successor of the same function of `n` and
`m`, recursing on either argument; nothing else is trusted
(`compiler/idyllic-typecheck/src/nats.rs`, `NatRole`). A value of such a
type is held in the normal form `k + a₁·n₁ + … + aⱼ·nⱼ`: a natural number
`k` and a multiset of *atoms* `aᵢ` (stuck values of the type: variables,
metas, calls that cannot compute) each with its multiplicity `nᵢ ≥ 1`. So
`S (S n)`, `plus n 2` and `plus 1 (S n)` have the same normal form, `n + 2`,
and `plus n m` and `plus m n` have the same one. Only addition is
normalised: other functions (`times`) compute as their case trees say. A
`case` on a sum with constant `k > 0` takes the successor alternative with
the sum of constant `k − 1`; on constant `0` and no atoms, the zero
alternative; a sum of atoms alone is stuck. Read back, a sum is
constructors and calls again: a constant of at most 64 as that many
successors round the zero, a larger one by halves, `let h = … in S (plus h h)`
or `let h = … in plus h h` with `h` half of it read back the same way, so a
number takes as many terms as it has bits. A constant is held exactly up to
2¹²⁸; past that a sum's constant saturates [D-6.4]. IdyllBoot computes none
of this in one step [D-6.5].

Besides addition, a definition of either shape below is computed in one
step when it is given numbers (sums with no atoms), and as its case tree
says otherwise (`compiler/idyllic-typecheck/src/counting.rs`; nothing else is
trusted):

- *down one argument*: a case on one parameter, whose successor alternative
  is the same function of the field, every other argument unchanged, with the
  same thing added each time: the successor some number of times (`double`),
  another parameter by the type's addition (`times`), an `Int` literal by
  `Int`'s `+` (`toInt`), or the successor inside a box (`copied`). Given `n`,
  it is the function given zero, with `n` times that added;
- *down two at once*: of two parameters, a case on one and, in its successor
  alternative, a case on the other, whose successor alternative is the same
  function of the two fields with the successor some number of times round
  it (`equal`, `lessThan`, `compare`, `minus`, `max`, `min`). Given `a` and
  `b`, it is the function given `a − k` and `b − k`, `k` the smaller, with
  that many successors round it.

The same shapes make a program's run take one step (§14.8.2).

**6.6.5 Rows and grades.** An effect row in normal form is a *set* of
effects and a set of row variables (§9): order and repetition do not
matter, a nested row is flattened into the row containing it, and a row
that is a single variable is that variable. A grade in normal form is a
polynomial over grade atoms with constant coefficients (§8). Both are
compared by their normal forms (§7.5.4).

## 6.7 Signatures

**6.7.1 What a signature is.** A Core term is read against a **signature**
`Σ`: the global declarations its constants name, in order, each able to
mention those before it (and, within one recursive group, the others of
the group).

```
Σ ::= ·
    | Σ, data D : Δ_P → Δ_I → Type ℓ  where  { c₁ : A₁; …; cₙ : Aₙ }
    | Σ, codata K : Δ_P → Type ℓ  where  { d₁ : B₁; …; dₙ : Bₙ }
    | Σ, effect E : Δ_P → Effect  where  { op₁ : C₁; …; opₙ : Cₙ }
    | Σ, native κ : A
    | Σ, rec { f₁ : A₁ := M₁; …; fₙ : Aₙ := Mₙ }  status
status ::= transparent | instance | opaque | vouched
```

A **context** is a sequence of local entries:

```
Γ ::= · | Γ, x :^{r} A | Γ, x :^{r} A := M
```

`x :^{r} A := M` is a variable *with a definition* (a `let`, a top-level
non-recursive definition, a builtin or primitive, or a variable dependent
matching has solved, §7.8). A variable without a definition is *bound*.
The grade `r` is §8's; this chapter and chapter 7 write it only where it
matters.

**6.7.2 The initial context.** Every module is checked in the context
`Γ₀` of the seventeen builtin types and the eight primitives, in that
order, at the uniques of §6.3.2 and §6.3.4, each a variable *with* a
definition:

$$
\Gamma_0 = (b :^{\omega} \mathsf{kind}(b) := \mathsf{LitTy}(b))_{b \in \text{Builtin}},\;
           (p :^{\omega} \mathsf{type}(p) := \mathsf{Prim}(p))_{p \in \text{Prim}}
$$

where `kind(Div) = Effect`, `kind(b) = Type 0` for every other builtin,
and `type(p)` is the type of §6.3.4 with each argument at grade `1`
(`builtin_type`, `prim_type`, `compiler/idyllic-typecheck/src/lib.rs`).

**6.7.3 A program.** A module elaborates to: a signature (its data types,
codata types, effects, natives and recursive groups, after those of the
packages it depends on and of the prelude); and a term in context `Γ₀`,
its trailing expression (or `main ()`) under its top-level non-recursive
definitions as `let`s, outermost first (`TypeCheckResult::program`).
Non-recursive top-level definitions of *other* packages are constants
whose value is known (`globals`): they unfold (`Eq-Delta-Global`,
§7.5.3).

**6.7.4 Recursive definitions.** Every member of a recursive group (a
strongly connected component of the dependency graph, §11) is a constant
`f : A := M`, where `M` is closed but for the context the group was
defined in: a top-level group's `M` mentions the top-level definitions
before it; a group nested in another definition (a local `let` or `where`)
mentions the variables around it, and every use of it sees the same
variables at the same levels (`RecDef`). Its **status** is decided once
its group has been checked (§7.10):

- `transparent`: a top-level group seen to terminate (or be productive).
  It unfolds in conversion, when applied to enough arguments that its
  case tree can choose a right-hand side (`Eq-Unfold`, §7.5.3);
- `instance`: an instance (§11) that is not transparent. It unfolds only
  where a `case` reads a type or a superclass off it (`Eq-Unfold-Instance`);
- `opaque`: a group nested under a binder (which never unfolds, whether or
  not it terminates); a group seen to end only by following what it calls
  (§7.10.5) or only with the calls under its `! Div` lambdas left out; or a
  group that may not terminate and says `! Div` (§7.10.6);
- `vouched`: a group marked `@terminating` (§7.10.7), which never unfolds.

A group that is neither seen to terminate, nor says `! Div`, nor is
vouched for, is refused (§7.10.6).

**6.7.5 Data types.** A data declaration

$$
\mathsf{data}\;D : \Delta_P \to \Delta_I \to \mathsf{Type}\,\ell\;\mathsf{where}\;\{c_i : A_i\}
$$

has **parameters** `Δ_P` (the binders written after the name, uniform in
every constructor), **indices** `Δ_I` (the arguments of its kind, which
each constructor chooses), a universe level `ℓ` (§6.8) and constructors.
Each constructor's type is

$$
A_i \;=\; \{\Delta_P\}^{0} \to \{\Delta_{c_i}\}^{0} \to (\Phi_{c_i})^{1} \to D\;\overline{x_P}\;\overline{I_{c_i}}
$$

the parameters as erased implicit binders, then the constructor's own
erased implicit binders `Δ_{c_i}`, then its **fields** `Φ_{c_i}`, each an
explicit binder of grade `1`, and a result: `D` applied to the parameters,
as variables, then to index terms `I_{c_i}`. An implicit binder after an
explicit one, or one that is not erased, is refused (`CtorImplicit`); a
result that is not `D` applied to its parameters is refused
(`CtorResult`); a kind that does not end in `Type ℓ` is refused
(`DataKindNotType`). The count of implicit binders before the fields is
`CtorInfo.params`. A data type with indices must be declared with
constructor types (`data D : kind where`); without them the kind is
`Δ_P → Type ℓ` and each constructor lists its field types
(`IndexedNeedsSignatures`).

The builtin `Bool` behaves as a data type with constructors `True` and
`False` (alternatives with `Bool` heads, §6.3.10). A data type with no
constructors is allowed (`data Void`).

**6.7.6 Codata types.** A codata declaration has parameters only (no
indices) and destructors. A destructor's type is

$$
B_j \;=\; \{\Delta_P\}^{0} \to (\mathit{self} :^{r_j} K\;\overline{x_P}) \to B'_j
$$

the codata type's parameters, erased, then the value observed as its
first explicit argument (default grade `0..1`, §8), then the rest, which
may bind further arguments, have effects, and mention earlier
destructors' observations of `self` (`Snd : (p : Sigma a b) → b p.Fst`). A
destructor whose first explicit argument is not `K` at its parameters is
refused (`DtorSelf`). A destructor that binds a type makes the codata type
large (§6.8.3). A type variable bound before the value is refused.
(`docs/CODATA.md`.) Both implementations have codata [D-6.3].

**6.7.7 Natives.** `@native κ : A` declares a constant implemented by
every back end. Only the prelude and `Std` may declare natives
(`NativeOutsideStd`), and only for the names the back ends know
(`UnknownNative`). To the type theory a native is a constant that never
computes: `arrayLen #[1; 2]` is a neutral term in a type, not `2`. Native
*types* (`Array`, `Thunk`, `Ref`, mutable arrays, …) are declared before
data types; native operations after them. Each native type's parameters
are taken to be strictly positive (§6.9.5); only `Array`'s and `Thunk`'s
are covariant (§6.9.6).

**6.7.8 Effects.** An effect declaration has parameters with kinds, is
of kind `Δ_P → Effect` (or `Effect []` when an operation is `@many`,
§9), and declares operations, each of type
`{Δ_P}^0 → {Δ_op}^0 → A → B` (`OpSignature`). Their typing is §9's; they
take part in strict positivity with data types (§6.9).

## 6.8 Universes of declarations

**6.8.1 The universe of a data type.** A data type lives in `Type ℓ`
where

- `ℓ` is the level its kind is written to end in, `Type ℓ`; or, with no
  kind written,
- the largest level of a *large* data type a field of it is headed by
  (a trait whose superclass has an associated type, a record holding such
  a record, computed to a fixed point over the declarations of one batch,
  `inherited_levels`); or else
- `0`.

**6.8.2 Fields are no larger than their type.** Every field of every
constructor of `D`, and every part of a field (each domain and each
codomain of a field that is a function type, the value type of a
computation type), must live in `Type ℓ′` with `ℓ′ ≤ ℓ` (`LargeField`).
Formally, for each field `y : F` of `cᵢ` in context
`Δ_P, Δ_{cᵢ}, Φ_{<y}`:

$$
\dfrac{\Gamma \vdash F : \mathsf{Type}\,\ell' \qquad \ell' \le \ell}
      {\Gamma \vdash F\ \mathsf{field\ of}\ D}
\;\textsf{(T-Field)}
$$

An implicit argument of a constructor may be larger than `ℓ` only if it
is **forced**: one of the variables the result's index terms determine
(the `a` of `Nil : Vec Z a`), for then the type says what it is and the
value hides nothing. A data type's parameters do not count: `Vec : Nat →
Type → Type` is a type of `Type 1` whose values are in `Type`.

**Example.** `data U = U Type` is refused: its field `Type` lives in
`Type 1` and `U` in `Type`. `data U : Type 1 = U Type` is accepted.

**6.8.3 Codata.** A codata type lives in `Type ℓ` for the level its kind
gives, or, with none, `Type 1` when a destructor binds a type and `Type`
otherwise; its destructors' types after the value are held to it as
fields are. There is no impredicativity for codata either.

**6.8.4 Why.** With `Type : Type`, or a data type of `Type` holding any
type, Girard's paradox gives a term that loops without recursion. The
universe hierarchy and strict positivity (§6.9) together are what make
every pure term of a well-formed signature terminate (Conjecture 7.15.2).

## 6.9 Strict positivity

A data type, codata type or effect may appear in what it is made of only
*strictly positively*: to the right of every arrow. Without this,
`data Bad = Bad (Bad → Int)` gives `λb. case b of Bad f → f b` applied to
itself, a loop with no recursion (`compiler/idyllic-typecheck/src/positivity.rs`,
`IdyllBoot/src/Positivity.idl`).

**6.9.1 Groups and parts.** The declarations of a module that mention
each other are taken in strongly connected groups `G` (a set of data
types, codata types and effects). Each member has **parts**:

| Part | Of | Rule |
| --- | --- | --- |
| field | a constructor's field (and a codata destructor's type after the value) | strictly positive, §6.9.3 |
| index | an index term of a constructor's result | no member of `G` at all |
| takes | what an operation takes (its argument types) | strictly positive |
| gives | what an operation gives back (its result type) | no member of `G` at all |

An operation's argument is a field of the computation tree
`Tree E x = Done x | Op A (B → Tree E x)`; its result is to the left of
an arrow in that tree, which is why it may not mention the group. An index
is an equation the matcher learns (`IsA : Is (Ask X)`), which holds of one
type and not of a larger, so no fixed point can be taken of it.

**6.9.2 The judgment.** `G ⊢⁺ A` reads "every member of `G` occurs in `A`
only strictly positively". `G # A` reads "no member of `G` occurs in `A`",
where occurring includes occurring in the definition of a recursive
constant `A` is stuck on (`made_of`), and in what is around a nested one.

**6.9.3 Rules.**

$$
\dfrac{G \mathrel{\#} A}{G \vdash^{+} A}\;\textsf{(T-Pos-Absent)}
\qquad
\dfrac{G \mathrel{\#} r \quad G \mathrel{\#} q \quad G \mathrel{\#} A \qquad G \vdash^{+} B \qquad G \vdash^{+} \varepsilon}
      {G \vdash^{+} (x :^{r,q} A) \to B \mathbin{!} \varepsilon}
\;\textsf{(T-Pos-Pi)}
$$

$$
\dfrac{D \in G \qquad G \mathrel{\#} M_i \;\;(\text{each } i)}
      {G \vdash^{+} D\;\overline{M}}
\;\textsf{(T-Pos-Self)}
\qquad
\dfrac{D' \notin G \qquad \text{for each } i:\; G \mathrel{\#} M_i \;\text{ or }\; (\mathsf{pos}_{D'}(i) \;\wedge\; G \vdash^{+} M_i)}
      {G \vdash^{+} D'\;\overline{M}}
\;\textsf{(T-Pos-Nested)}
$$

$$
\dfrac{G \vdash^{+} e_1 \;\cdots\; G \vdash^{+} e_n \qquad G \mathrel{\#} \rho_1 \;\cdots\; G \mathrel{\#} \rho_k}
      {G \vdash^{+} \{e_1, \dots, e_n \mid \rho_1, \dots, \rho_k\}}
\;\textsf{(T-Pos-Row)}
$$

In `T-Pos-Nested`, `D′` is a data type, codata type, effect or native type
declared outside `G` and `pos_{D′}(i)` says that `D′` uses its `i`-th
parameter strictly positively (§6.9.5). Index arguments of `D′` count as
parameters that are not positive. No other rule applies: a member of `G`
under a variable head (`f (T a)`), in a `case`, in a stuck call, in a box
type or anywhere else is refused. A member applied to arguments that
mention the group (`T (T a)`) is refused by `T-Pos-Self`, though it would
be a least fixed point too, so that the rule stays simple.

A group is accepted when every field and takes part of every member is
`G ⊢⁺`, and every index and gives part is `G #`. The error says where the
member appeared (`NotStrictlyPositive`: left of an arrow; in its own
argument; nested in a non-positive parameter of another type; in an index
or what an operation gives; somewhere nothing is known about).

**6.9.4 When.** Positivity is judged once the declarations are *closed*
(§7.14): every metavariable in their types solved. A field with an
unknown in it would otherwise pass, and become a non-positive occurrence
once the unknown is found.

**6.9.5 Polarity of parameters.** `pos_D(i)` is decided by the same
test, reading the `i`-th parameter of `D` as the thing looked for. Within
a group it is the **greatest fixed point**: every parameter starts
positive and is demoted until nothing changes. Natives' parameters are
all positive. So `data Rose a = Node a (List (Rose a))` is accepted
(`List` is positive in its parameter), and with
`data Neg a = Neg (a → Int)`, `data Bad = Bad (Neg Bad)` is refused.

**6.9.6 Variance.** Subtyping (§7.6) widens the arguments of a data type
only at its **covariant** parameters. `cov_D(i)` is decided by the
positivity test with one change: inside another type `D′`, a parameter may
appear only in arguments for `D′`'s covariant parameters, and of the
native types only `Array` and `Thunk` have covariant parameters (none of
the types changed in place: `Ref`, mutable arrays, `TVar`, channels). The
covariant parameters are a subset of the positive ones, again the greatest
fixed point. So `data Cell a = Cell (Ref a)` is positive in `a` but not
covariant: a `Cell` widened could be written at the wider type and read at
the narrower.

**Note.** The module comment of `positivity.rs` says only `Array`'s
parameter is covariant; the code (`natives.rs`) makes `Thunk`'s covariant
too, as §10 needs [D-6.2].

## 6.10 Well-formed signatures

The judgment `⊢ Σ` reads "`Σ` is a well-formed signature".

$$
\dfrac{}{\vdash \cdot}\;\textsf{(T-Sig-Empty)}
$$

$$
\dfrac{\vdash \Sigma \qquad \Gamma_0 \vdash_{\Sigma} \Delta_P \to \Delta_I \to \mathsf{Type}\,\ell \;\mathsf{type}
       \qquad \Gamma_0 \vdash_{\Sigma, D} A_i \;\mathsf{type},\ A_i\ \text{of the shape of §6.7.5}
       \qquad \text{fields per §6.8.2} \qquad \text{positivity per §6.9}}
      {\vdash \Sigma, \mathsf{data}\;D : \Delta_P \to \Delta_I \to \mathsf{Type}\,\ell\;\mathsf{where}\;\{c_i : A_i\}}
\;\textsf{(T-Sig-Data)}
$$

$$
\dfrac{\vdash \Sigma \qquad \Gamma_0 \vdash_{\Sigma, K} B_j \;\mathsf{type},\ B_j\ \text{of the shape of §6.7.6}
       \qquad \text{positivity per §6.9}}
      {\vdash \Sigma, \mathsf{codata}\;K : \Delta_P \to \mathsf{Type}\,\ell\;\mathsf{where}\;\{d_j : B_j\}}
\;\textsf{(T-Sig-Codata)}
$$

$$
\dfrac{\vdash \Sigma \qquad \Gamma_0 \vdash_{\Sigma} A \;\mathsf{type} \qquad \kappa\ \text{a known native, in Std}}
      {\vdash \Sigma, \mathsf{native}\;\kappa : A}
\;\textsf{(T-Sig-Native)}
$$

$$
\dfrac{\vdash \Sigma \qquad \Gamma \vdash_{\Sigma} A_i \;\mathsf{type}
       \qquad \Gamma \vdash_{\Sigma'} M_i : A_i \;\;\text{with}\; \Sigma' = \Sigma, \{f_j : A_j\}_{j}\ \text{opaque}
       \qquad \mathsf{status}\ \text{per §7.10}}
      {\vdash \Sigma, \mathsf{rec}\;\{f_i : A_i := M_i\}_i\;\mathsf{status}}
\;\textsf{(T-Sig-Rec)}
$$

`T-Sig-Rec` checks the bodies with every member of the group a constant
that does not unfold (`status` is decided only after); `Γ` is the context
the group is defined in (§6.7.4). Effect declarations are well formed by
§9 and by the positivity rules above. Within one declaration batch
the data types, codata types and effects are declared together (their
kinds first, then their constructors, destructors and operations), so that
they may mention each other; a data type whose constructors are not all
declared yet cannot be matched on (`whole_data`).

## Sources

- `compiler/idyllic-typecheck/src/core.rs` (Core, notes, equality),
  `value.rs` (values, environments, `NatSum`, `Poly`, rows), `eval.rs`
  (evaluation and read-back), `lib.rs` (module documentation, `CtorInfo`,
  `DtorInfo`, `RecDef`, `TypeCheckResult`, `Ctx::initial`, `builtin_type`,
  `prim_type`, error kinds), `elab.rs` (`declare_datas`, `inherited_levels`,
  `data_level`, `ctor_fields`), `positivity.rs`, `natives.rs`, `nats.rs`,
  `handlers.rs` (`EffectInfo`, `OpInfo`), `closing.rs`.
- `compiler/idyllic-builtins/src/lib.rs` (`Builtin`, `Prim`),
  `compiler/idyllic-ast/src/lib.rs` (`Lit`, `Icit`).
- `IdyllBoot/src/Core.idl`, `Value.idl`, `Eval.idl`, `Datas.idl`,
  `Positivity.idl`.
- `idyll-eval/src/lib.rs` (module documentation: what running Core means).
- `TUTORIAL.md`: "Types are values too", "Data types", "What a data type may
  hold", "Indexed families", "Proofs", "Codata and copatterns".
- `docs/CODATA.md`, `docs/CODATA-PORT.md`.
