# 7. Typing

**Status: draft.**

This chapter gives the type system of Core (§6): well-formed contexts,
types and terms, definitional equality (conversion), subtyping
(cumulativity), inductive families and dependent `case`, dependent
pattern matching and coverage, recursive definitions and termination,
codata, and the restrictions that keep types total. Three parts of the
type system have chapters of their own and are only referred to here:
grades, usage and boxes (§8), effects, rows and handlers (§9), and `Thunk`
(§10). Chapter 11 says how the surface elaborates to the Core typed here.

## 7.1 Judgments

**7.1.1 The judgments.** All judgments are relative to a signature `Σ`
(§6.7), written as a subscript `⊢_Σ` only where it changes.

| Judgment | Reading | Section |
| --- | --- | --- |
| `⊢ Σ` | `Σ` is a well-formed signature | §6.10 |
| `⊢ Γ` | `Γ` is a well-formed context | §7.2 |
| `Γ ⊢ A type` | `A` is a type: sugar for `Γ ⊢ A : Type ℓ` for some `ℓ` | §7.3 |
| `Γ ⊢ M : A` | `M` is a pure term of type `A` | §7.3–§7.11 |
| `Γ ⊢ M : A ! ε` | `M` is a computation of type `A` with effects `ε` | §9 |
| `Γ ⊢ M ≡ N` | `M` and `N` are convertible (definitionally equal) | §7.5 |
| `Γ ⊢ A ≤ B` | a term of type `A` may be used where a `B` is wanted | §7.6 |
| `Γ ⊢ ū ≐ v̄ ⇒ U` | unifying indices gives `U` (a refinement, absurdity, or stuck) | §7.8.3 |

`Γ ⊢ M : A` is `Γ ⊢ M : A ! {}`: a pure term is a computation with the
empty row. **This chapter states every rule at the empty row and without
usage accounting.** §8 refines each rule with the grade each variable is
used at (contexts `x :^{r} A`, and the operations `0·Γ`, `r·Γ`,
`Γ₁ + Γ₂`), and §9 with the effect row; neither changes which types a term
has in the rules below, only which terms are accepted.

**7.1.2 Reading the rules.** A rule's premises are checked
left to right; a type in the conclusion that is written as a term (such
as `B[N/x]`) stands for any type convertible with it (rule `T-Conv`).
Where the rules leave a choice (the domain of a lambda, §7.4.2), any
choice that gives a derivation is allowed; elaboration (§11) makes the
choice and must make one that gives a derivation.

**7.1.3 No independent checker.** No implementation checks Core against
these rules after elaboration (§6.1.2). The rules are the specification
elaboration is held to: a conforming implementation must refuse every
program whose Core has no derivation, and accept every program whose
Core has one and passes the other checks of §6, §8–§11.

## 7.2 Contexts

$$
\dfrac{}{\vdash \cdot}\;\textsf{(T-Ctx-Empty)}
\qquad
\dfrac{\vdash \Gamma \qquad \Gamma \vdash A\;\mathsf{type}}
      {\vdash \Gamma, x :^{r} A}
\;\textsf{(T-Ctx-Bind)}
\qquad
\dfrac{\vdash \Gamma \qquad \Gamma \vdash A\;\mathsf{type} \qquad \Gamma \vdash M : A}
      {\vdash \Gamma, x :^{r} A := M}
\;\textsf{(T-Ctx-Def)}
$$

`Γ₀` (§6.7.2) is well formed. A variable with a definition is one whose
value conversion may use (`Eq-Delta`, §7.5.3). Implementations call the
two kinds of entry *bound* (`BinderInfo` with `unknown()` true) and
*defined*.

## 7.3 Universes, primitives, variables and constants

**7.3.1 Universes.** `Type ℓ : Type (ℓ+1)` for every level, and nothing
is of type `Type ℓ` for itself (no `Type : Type`):

$$
\dfrac{\vdash \Gamma}{\Gamma \vdash \mathsf{Type}\,\ell : \mathsf{Type}\,(\ell+1)}
\;\textsf{(T-Type)}
$$

A type in one universe is in every larger one by subsumption
(`Sub-Univ`, §7.6).

**7.3.2 Primitive types.**

$$
\dfrac{\vdash \Gamma \qquad b \ne \mathsf{Div}}{\Gamma \vdash b : \mathsf{Type}\,0}
\;\textsf{(T-LitTy)}
\qquad
\dfrac{\vdash \Gamma}{\Gamma \vdash \mathsf{Div} : \mathsf{Effect}}
\;\textsf{(T-Div)}
$$

So `Unit`, `Int`, `Bool`, `String`, `Char`, the sized integers, `Float`,
`Float32`, and also `Grade` and `Effect`, are types of `Type 0`. (These
are also the values of the definitions of `Γ₀`.)

**7.3.3 Literals.**

$$
\dfrac{\vdash \Gamma}{\Gamma \vdash \mathit{lit} : \mathsf{type}(\mathit{lit})}
\;\textsf{(T-Lit)}
$$

where `type(())=Unit`, `type(n)=Int`, `type(True)=type(False)=Bool`,
`type("…")=String`, `type('c')=Char`, a `Float` literal's is `Float`, a
`Float32` literal's `Float32`, and a word literal `(w, b)`'s is the sized
type of width `w` (`lit_builtin`). A word literal's bits must be a value
of its type; the surface refuses an integer that does not fit
(`NumberTooLarge`, §11: `(300 : Int8)` is refused, `(200 : UInt8)` is
`200 : UInt8`).

**7.3.4 Primitives.**

$$
\dfrac{\vdash \Gamma}{\Gamma \vdash p : \mathsf{type}(p)}
\;\textsf{(T-Prim)}
$$

with `type(p)` from §6.3.4, each argument at grade `1`.

**7.3.5 Variables and constants.**

$$
\dfrac{\vdash \Gamma \qquad (x :^{r} A) \in \Gamma \;\text{or}\; (x :^{r} A := M) \in \Gamma}
      {\Gamma \vdash x : A}
\;\textsf{(T-Var)}
\qquad
\dfrac{\vdash \Gamma \qquad (\kappa : A) \in \Sigma}
      {\Gamma \vdash \kappa : A}
\;\textsf{(T-Const)}
$$

`(κ : A) ∈ Σ` holds for a data type `D` at its kind
`Δ_P → Δ_I → Type ℓ`, a constructor at its type (§6.7.5), a codata type at
its kind, a destructor at its type (§6.7.6), an effect at its kind and an
operation at its type (§9), a native at its declared type, and a member of
a recursive group at its signature. While a recursive group is checked, its
members are in `Σ` already, as constants that do not unfold (§6.10,
`T-Sig-Rec`).

**7.3.6 Notes.** A note never changes a type (§6.3.13):

$$
\dfrac{\Gamma \vdash M : A}{\Gamma \vdash \langle n \rangle M : A}
\;\textsf{(T-Note)}
$$

**Note.** The notes `Erased` and `Forced` assert facts about usage that
§8 checks (an `Erased` argument is for a grade-`0` parameter; a `Forced`
`case` is on an erased scrutinee with at most one possible constructor,
§7.7.4). `Has(A)` asserts the type of a `case`, and must be convertible
with the type the `case` has.

**7.3.7 Error.**

$$
\dfrac{\vdash \Gamma \qquad \Gamma \vdash A\;\mathsf{type}}{\Gamma \vdash \bot_{\mathsf{err}} : A}
\;\textsf{(T-Error)}
$$

`⊥err` is there only so that an implementation can go on after an error it
has reported (§6.3.14), and under a `Goal` note; a program that is run has
none elsewhere.

**7.3.8 Conversion.**

$$
\dfrac{\Gamma \vdash M : A \qquad \Gamma \vdash A \equiv B \qquad \Gamma \vdash B\;\mathsf{type}}
      {\Gamma \vdash M : B}
\;\textsf{(T-Conv)}
$$

(`T-Conv` is the special case of `T-Sub`, §7.6, for `≤` given by `≡`.)

## 7.4 Functions and `let`

**7.4.1 Function types.** A function type lives in the larger of the
universes of its domain and codomain:

$$
\dfrac{\Gamma \vdash r : \mathsf{Grade} \qquad \Gamma \vdash q : \mathsf{Grade}
       \qquad \Gamma \vdash A : \mathsf{Type}\,\ell_1
       \qquad \Gamma, x :^{0} A \vdash B : \mathsf{Type}\,\ell_2}
      {\Gamma \vdash (x :^{r,q}_{i} A) \to B : \mathsf{Type}\,(\max(\ell_1,\ell_2))}
\;\textsf{(T-Pi)}
$$

for each icit `i`. `B` may be a computation type `B′ ! ε`, which lives in
`B′`'s universe (§9). The grades `r` (how the function uses `x`) and `q`
(how `B` uses `x`) are §8's; forming the type checks `B` against `q`
(§8). The binder is added at grade `0` for the subject because a type is
not part of the computation (§8, "a term isn't charged for its types").

**Example.** `(a : [0] Type) → a → a : Type 1`, since its domain `Type`
is in `Type 1`; it is not in `Type`.

**7.4.2 Abstraction and application.**

$$
\dfrac{\Gamma \vdash (x :^{r,q}_{i} A) \to B\;\mathsf{type} \qquad \Gamma, x :^{r} A \vdash M : B}
      {\Gamma \vdash \lambda x.\,M : (x :^{r,q}_{i} A) \to B}
\;\textsf{(T-Lam)}
$$

$$
\dfrac{\Gamma \vdash M : (x :^{r,q}_{i} A) \to B \qquad \Gamma \vdash N : A}
      {\Gamma \vdash M\,N : B[N/x]}
\;\textsf{(T-App)}
$$

The domain `A` and icit `i` of `T-Lam` are not in the term (§6.3.6): any
that give a derivation will do. `T-App` is the same for every icit: an
implicit or auto argument is an ordinary argument in Core. When `B`
mentions `x` (the application is *dependent*), or `r` is `0` (the
argument is *erased*), `N` must be pure (§7.12.2). When `B` is a
computation type, `M N` is a computation (§9).

**7.4.3 Let.** A `let` whose right-hand side is pure is a definition the
types may see; one whose right-hand side has effects is a variable whose
value the types do not know:

$$
\dfrac{\Gamma \vdash N : A \qquad \Gamma, x :^{r} A := N \vdash M : B}
      {\Gamma \vdash \mathsf{let}\;x = N\;\mathsf{in}\;M : B[N/x]}
\;\textsf{(T-Let)}
$$

$$
\dfrac{\Gamma \vdash N : A \mathbin{!} \varepsilon \qquad \varepsilon \ne \{\}
       \qquad \Gamma, x :^{r} A \vdash M : B \mathbin{!} \varepsilon' \qquad x \notin \mathrm{fv}(B)}
      {\Gamma \vdash \mathsf{let}\;x = N\;\mathsf{in}\;M : B \mathbin{!} (\varepsilon \cup \varepsilon')}
\;\textsf{(T-Let-Eff)}
$$

In `T-Let-Eff` the variable `x` is *bound*, not defined: `IEq x 3` is not
`IEq 3 3` though `N` computes `3`; and the type of the body may not
mention `x` (`EffectfulLetEscapes`: "a type cannot depend on this"). The
effect rows are §9's. A `let` has no grade of its own: `x`'s uses are
uses of what `N` uses (§8).

## 7.5 Conversion

Conversion `Γ ⊢ M ≡ N` is the least congruence on terms (closed under
every term former, going under binders with the context extended) that
contains the rules below. It is decided by normalisation by evaluation
(§6.6): both sides are evaluated, and their values compared, head first,
forcing each value (expanding solved metavariables, retrying stuck
primitives) before its head is looked at (`Checker::unify`,
`compiler/idyllic-typecheck/src/unify.rs:154`; `unify`,
`IdyllBoot/src/Unify.idl:373`). Conversion is only ever asked of two
types, or of two terms of the same type.

**7.5.1 Equivalence and congruence.** `Eq-Refl`, `Eq-Sym`, `Eq-Trans`,
and `Eq-Cong` (if `M ≡ M′` then `C[M] ≡ C[M′]` for every one-hole context
`C`, the hole possibly under binders) hold. In particular two neutral
terms are convertible when their heads are the same and their spines are
convertible elimination by elimination; two stuck `case`s are convertible
when they have the same heads in the same order and their bodies are
convertible on the same fresh variables.

**7.5.2 Notes.**

$$
\dfrac{}{\Gamma \vdash \langle n \rangle M \equiv M}\;\textsf{(Eq-Note)}
$$

**7.5.3 Computation.**

$$
\dfrac{}{\Gamma \vdash (\lambda x.\,M)\,N \equiv M[N/x]}\;\textsf{(Eq-Beta)}
\qquad
\dfrac{}{\Gamma \vdash \mathsf{let}\;x = N\;\mathsf{in}\;M \equiv M[N/x]}\;\textsf{(Eq-Zeta)}
$$

$$
\dfrac{(x :^{r} A := N) \in \Gamma}{\Gamma \vdash x \equiv N}\;\textsf{(Eq-Delta)}
\qquad
\dfrac{\kappa\ \text{a definition of another package with known value}\ N}{\Gamma \vdash \kappa \equiv N}\;\textsf{(Eq-Delta-Global)}
$$

$$
\dfrac{c\ \text{has}\ n\ \text{arguments} \qquad (c\;\bar{y} \to M) \in \overline{\mathit{alts}} \qquad |\bar{y}| = n}
      {\Gamma \vdash \mathsf{case}\;c\;N_1 \dots N_n\;\mathsf{of}\;\{\overline{\mathit{alts}}\} \equiv M[\bar{N}/\bar{y}]}
\;\textsf{(Eq-Iota)}
\qquad
\dfrac{(b \to M) \in \overline{\mathit{alts}}}
      {\Gamma \vdash \mathsf{case}\;b\;\mathsf{of}\;\{\overline{\mathit{alts}}\} \equiv M}
\;\textsf{(Eq-Iota-Bool)}
$$

$$
\dfrac{}{\Gamma \vdash \mathsf{unbox}\,[M] \equiv M}\;\textsf{(Eq-Unbox)}
\qquad
\dfrac{(d \to M) \in \overline{\mathit{ms}}}{\Gamma \vdash (\mathsf{cocase}\,\{\overline{\mathit{ms}}\}).d \equiv M}\;\textsf{(Eq-Proj)}
\qquad
\dfrac{d\ \text{a destructor of a type with}\ k\ \text{parameters}}{\Gamma \vdash d\;P_1 \dots P_k\;M \equiv M.d}\;\textsf{(Eq-Dtor)}
$$

`Eq-Iota`'s `N₁ … Nₙ` are all of `c`'s arguments, its implicit ones
(the data type's parameters among them) first, matching the variables of
the alternative (§6.3.10).

**Primitives.**

$$
\dfrac{\mathit{lit}_1, \mathit{lit}_2\ \text{literals} \qquad \llbracket p \rrbracket(\mathit{lit}_1, \mathit{lit}_2) = \mathit{lit}}
      {\Gamma \vdash p\;\mathit{lit}_1\;\mathit{lit}_2 \equiv \mathit{lit}}
\;\textsf{(Eq-Prim)}
$$

where `⟦p⟧` is: on two `Int`s, `+`, `*`, `-` modulo `2⁶⁴` (two's
complement, wrapping), `/` rounding toward zero and `%` with the sign of
the dividend (both wrapping, `minInt / −1 = minInt`), `<` and `==` giving
a `Bool`; on two `String`s, `++` concatenation. `⟦/⟧` and `⟦%⟧` are
**undefined on a zero divisor**: `1 / 0` is stuck in a type (and stops the
program at run time, [D-7.4]). No algebraic law is applied: `n + 0` is not
`n` and `n + 1` is not `1 + n` for an `Int` variable `n`, while
`2 + 3 * 4` is `14`. Natives never compute in conversion (§6.7.7).

**Recursive definitions.** A `transparent` definition (§6.7.4) unfolds
when applied to enough arguments that its case tree chooses a right-hand
side:

$$
\dfrac{(f : A := \lambda x_1 \dots x_n.\,T) \in \Sigma\ \mathsf{transparent}
       \qquad \mathsf{choose}(T[\bar{N}/\bar{x}]) = M}
      {\Gamma \vdash f\;N_1 \dots N_n \equiv M}
\;\textsf{(Eq-Unfold)}
$$

Here `n` is the number of lambdas the definition's body starts with (its
*arity*, looking through notes), `T` is its case tree (§7.8), and
`choose(T)` is defined when evaluating the tree takes a branch at every
`case` (each scrutinee converts to a constructor applied to arguments, or
a `Bool` literal), going through `let`s, down to a term that is not a
`case`, which is `M`; it is undefined when some scrutinee is stuck. So
`plus (S n) m ≡ S (plus n m)`, while `plus n m` for a variable `n` stays
the neutral `plus n m`, never the stuck `case` it would unfold to
(`Checker::unfold`, `compiler/idyllic-typecheck/src/termination.rs:364`).
A case tree that splits on its result (copatterns, a `cocase` in the
tree) goes on only into the method a projection next in the spine chooses:
`(nats n).Tail ≡ nats (n+1)`, but `nats n` alone never unfolds
(`eval_tree_on`, `termination.rs:391`; Agda's rule).

$$
\dfrac{(f : A := \lambda \bar{x}.\,T) \in \Sigma\ \mathsf{instance}
       \qquad \mathsf{choose}(T[\bar{N}/\bar{x}]) = M}
      {\Gamma \vdash \mathsf{case}\;f\;\bar{N}\;\mathsf{of}\;\{c\;\bar{y} \to y_j\} \equiv \mathsf{case}\;M\;\mathsf{of}\;\{c\;\bar{y} \to y_j\}}
\;\textsf{(Eq-Unfold-Instance)}
$$

An `instance` definition unfolds only under a `case` with one alternative
that reads one field, a field that is a type or a superclass
(`CtorInfo.opens`), so that `Elem (List Int)` is `Int` in a type while a
method stays a call of the instance's (`Checker::opened`,
`termination.rs:458`).

`opaque` and `vouched` definitions, and every recursive definition nested
under a binder, **never unfold**: two such calls are convertible only when
their heads are the same constant and their arguments are convertible.

**7.5.4 Normal forms of rows, grades and natural numbers.**

$$
\dfrac{}{\Gamma \vdash B \mathbin{!} \{\} \equiv B}\;\textsf{(Eq-Comp-Pure)}
\qquad
\dfrac{D\ \text{of natural numbers} \qquad \mathrm{nf}_{D}(M) = \mathrm{nf}_{D}(N)}{\Gamma \vdash M \equiv N}\;\textsf{(Eq-Nat)}
$$

Rows are convertible when their normal forms are (`Eq-Row`, §9.3.3), and
grades when theirs are (`Eq-Grade`, §8.2.3):

- `nf_row` (§6.6.5, §9) treats a row as a set of effects and a set of row
  variables, two effects being the same when their printed keys are (after
  expanding solved metavariables, and identifying a family given to an
  effect up to η and δ, `effect_key`).
- `nf_grade` (§8) is the polynomial normal form over the commutative
  semiring of grades: `r + r ≡ 2·r`, `r·s ≡ s·r`; a range between two
  constants is a constant.
- `nf_D` (§6.6.4) is the sum normal form of a type `D` of natural numbers:
  `S (S n) ≡ plus n 2 ≡ plus 1 (S n)`, `plus n m ≡ plus m n`,
  `plus n Z ≡ n`; numbers are compared as machine integers. Only addition
  is normalised.

**7.5.5 Extensionality.**

$$
\dfrac{x \notin \mathrm{fv}(M)}{\Gamma \vdash M \equiv \lambda x.\,M\,x}\;\textsf{(Eq-Eta)}
$$

$$
\dfrac{\Gamma \vdash M_1 \equiv N.d_1 \quad \cdots \quad \Gamma \vdash M_n \equiv N.d_n}
      {\Gamma \vdash \mathsf{cocase}\,\{d_1 \to M_1; \dots; d_n \to M_n\} \equiv N}
\;\textsf{(Eq-Eta-Cocase)}
$$

`Eq-Eta` is applied whenever one side is a lambda: the other side is
applied to a fresh variable. `Eq-Eta-Cocase` is applied only when one side
*is* a `cocase`: a value of a codata type is never expanded into one by its
type, which for a recursive codata type would never end. Two `cocase`s are
convertible when they have methods for the same destructors, convertible
method by method. Two definitions of one stream are therefore not
convertible (`docs/CODATA.md`).

**There are no other η-rules.** In particular there is none for `Unit`
(a variable `x : ()` is not convertible with `()`), for records and other
single-constructor data types (a pair is not its two projections paired),
or for boxes.

**7.5.6 Other values.** Two `handle` values are convertible when they read
back to syntactically equal terms (§6.5.1). `⊥err` converts with anything
(an implementation device, §6.3.14). Nothing else is convertible: in
particular two different constants, two different literals, two universes
of different levels (`Type 0 ≢ Type 1`; cumulativity is `≤`, not `≡`), and
two function types of different icits or grades.

**7.5.7 Decidability.** Conversion terminates on terms of a well-formed
signature: β, ζ and δ terminate because every pure term terminates
(Conjecture 7.15.2); `Eq-Unfold` applies only to definitions seen to
terminate and only when it makes progress; and nothing else unfolds.
This is the reason a recursive definition that is not seen to terminate is
not unfolded at all.

**7.5.8 Limits.** That conversion ends says nothing of when: `fib 90`, with
`fib` calling itself twice, ends after some 2⁶² calls, and a type may
mention it. An implementation therefore limits what checking works out, so
that checking any program ends in a verdict, and neither a proof nor an
error is made of what was not worked out:

- *A value is worked out when a type asks for it.* A definition's value is
  not part of checking it: `d = fib 90` is accepted however long `fib 90`
  takes, and runs as long as it takes (§12).
- *Strings.* `M ++ N` of two literals longer together than **1 MiB**
  (1 048 576 bytes of UTF-8) does not reduce (§7.5.3): it is neutral, equal
  to itself and to no literal.
- *Steps.* Checking one declaration (a top-level definition or group of
  mutually recursive ones, a data type, an effect, a native, or the
  program's expression) may take thirty million steps of evaluation,
  reading back and comparison, copying 32 bytes of a string being one, and
  240 MiB of stack. One that takes more is refused, `checking p takes too
  much work`, where it is defined; whatever was found
  wrong with it after that is not said, and the rest of the module is
  checked. What a step is, is the implementation's: a program is not to
  depend on where the limit lies, only on there being one. (The largest
  declaration in Std, the examples, the benchmarks and the published
  packages takes 1.6 million steps, and the largest in `IdyllBoot/` 3.1
  million; none takes more than 5 MiB of stack.)

(`compiler/idyllic-typecheck/src/work.rs`.) IdyllBoot has none of these
[D-7.10].

## 7.6 Subtyping and cumulativity

`Γ ⊢ A ≤ B` reads "a term of type `A` may be used where a `B` is wanted".
It is used where a term is checked against a type it was not built at
(`Checker::subtype`, `unify.rs:37`; `subtype`, `IdyllBoot/src/Unify.idl:42`):

$$
\dfrac{\Gamma \vdash M : A \qquad \Gamma \vdash A \le B \qquad \Gamma \vdash B\;\mathsf{type}}
      {\Gamma \vdash M : B}
\;\textsf{(T-Sub)}
$$

`≤` is given by the following rules, tried on the two types' values;
where none applies the two must be convertible (`Sub-Conv`).

$$
\dfrac{\Gamma \vdash A \equiv B}{\Gamma \vdash A \le B}\;\textsf{(Sub-Conv)}
\qquad
\dfrac{\ell \le k}{\Gamma \vdash \mathsf{Type}\,\ell \le \mathsf{Type}\,k}\;\textsf{(Sub-Univ)}
$$

Function types and computation types are compared by the rules of §8
and §9, which are part of `≤`: `G-SubPi` (§8.9) compares two function
types of the same icit, the actual grade fitting the wanted one
(`r₁ ⊑ r₂`), the type grades and **domains convertible**, and the
codomains by `≤`; `E-SubComp` and `E-SubPure` (§9.6) compare computation
types, covariantly in the row; `E-KindSub` (§9.1) puts `Effect` below
`Effect []`. Data types are compared by:

$$
\dfrac{D\ \text{a data type},\ \mathsf{Array}\ \text{or}\ \mathsf{Thunk}
       \qquad \text{for each } i:\;
       \begin{cases}\Gamma \vdash M_i \le N_i & \text{if } \mathsf{cov}_D(i),\ M_i, N_i\ \text{widen}\\
                    \Gamma \vdash M_i \equiv N_i & \text{otherwise}\end{cases}}
      {\Gamma \vdash D\;\bar{M} \le D\;\bar{N}}
\;\textsf{(Sub-Data)}
$$

- In `G-SubPi`, `r₁ ⊑ r₂` is §8's order on grades when both are constants
  (a function using its argument once, `(x : [1] a) → b`, fits where
  `a → b`, any number of uses, is wanted; not the other way), and
  `r₁ ≡ r₂` otherwise. The icits must be the same. **Domains are
  invariant**: they must be convertible, not compared contravariantly
  (`((x : [1] Int) → Int) → Int` does not fit `(Int → Int) → Int`). The
  codomains are compared by `≤` again [D-7.1].
- `E-SubComp` and `E-SubPure`: a function type is covariant in its row, as
  in Koka. `E-SubPure` does not apply when the smaller type is an unsolved
  metavariable (which is then solved by unification with `B ! ε`).
- `Sub-Data`: a type `D` *holds its parameters* when it is a data type,
  `Array` or `Thunk`; `cov_D(i)` is §6.9.6's variance; and an argument
  *widens* when it is a function type, a universe, or a type headed by a
  type that holds its parameters. Every other argument (an index, a
  parameter that is not covariant, an argument of any other shape) must be
  convertible. So `Maybe ((x : [1] Int) → Int) ≤ Maybe (Int → Int)`, but
  `Cell a` with `data Cell a = Cell (Ref a)` is invariant in `a`.

**Cumulativity** is `Sub-Univ` with `T-Sub`: `Int : Type 1` since
`Int : Type 0`. With `G-SubPi` and `Sub-Data` it reaches into codomains and
covariant data arguments: `f : Int → Type` may be used where an
`Int → Type 1` is wanted [D-7.1]. A metavariable standing for a type of
`Type ℓ` is never solved with a type of a larger universe
(`UniverseTooLarge`, §7.14): `id Type` for `id : {a : Type} → a → a` is
refused.

**Note.** `≤` is not closed under transitivity by a rule of its own; an
implementation decides it syntax-directed, by the shapes of the two
types' values (`Checker::subtype`).

## 7.7 Data types and `case`

**7.7.1 Formation and introduction.** A data type and its constructors
are constants (`T-Const`) at the types of §6.7.5:

$$
D : \Delta_P \to \Delta_I \to \mathsf{Type}\,\ell
\qquad
c : \{\Delta_P\}^{0} \to \{\Delta_c\}^{0} \to (\Phi_c)^{1} \to D\;\overline{x_P}\;\overline{I_c}
$$

So `c P̄ Q̄ F̄ : D P̄ Ī_c[P̄, Q̄, F̄]` by `T-App`. `Bool` is the builtin type
with constructors the literals `True` and `False` (`T-Lit`).

**7.7.2 Elimination.** A `case` on a value of a data type has, for each
constructor that the scrutinee's type does not rule out, an alternative
binding all of that constructor's arguments. Let `inst(c, P̄, Ī)` be the
unification problem that the constructor `c`'s arguments `ȳ`, as fresh
bound variables `ȳ : Δ_c^{all}[P̄]`, meet when `c ȳ` is to be a value of
type `D P̄ Ī`: the equations `P̄ ≐ ȳ_P` and `Ī ≐ Ī_c[ȳ]`.

For a scrutinee that is **not a bound variable**, the result type does not
depend on the alternative:

$$
\dfrac{\Gamma \vdash M : D\;\bar{P}\;\bar{I}
       \qquad \text{for each constructor } c \text{ of } D:\;
       \begin{cases}
         (c\;\bar{y} \to N_c) \in \overline{\mathit{alts}},\;\; \Gamma, \bar{y} : \Delta^{\mathit{all}}_c[\bar{P}] \vdash N_c : C & \\
         \text{or } c \text{ has no alternative and } \Gamma, \bar{y} \vdash \mathrm{inst}(c, \bar{P}, \bar{I}) \Rightarrow \bot &
       \end{cases}
       \qquad \Gamma \vdash C\;\mathsf{type}}
      {\Gamma \vdash \mathsf{case}\;M\;\mathsf{of}\;\{\overline{\mathit{alts}}\} : C}
\;\textsf{(T-Case)}
$$

For a scrutinee that **is a bound variable** `z` of `Γ`, the alternatives
are checked in the context refined by what each constructor teaches
(dependent elimination, after Cockx & Abel):

$$
\dfrac{(z :^{s} D\;\bar{P}\;\bar{I}) \in \Gamma
       \qquad \text{for each constructor } c \text{ of } D:\;
       \begin{cases}
         \Gamma, \bar{y} \vdash \mathrm{inst}(c, \bar{P}, \bar{I}),\; z \doteq c\,\bar{y} \Rightarrow (\Gamma_c, \sigma_c)
           \text{ and } (c\;\bar{y} \to N_c) \in \overline{\mathit{alts}},\;\; \Gamma_c \vdash N_c : C\sigma_c & \\
         \Gamma, \bar{y} \vdash \mathrm{inst}(c, \bar{P}, \bar{I}),\; z \doteq c\,\bar{y} \Rightarrow \bot
           \text{ and } c \text{ has no alternative} &
       \end{cases}}
      {\Gamma \vdash \mathsf{case}\;z\;\mathsf{of}\;\{\overline{\mathit{alts}}\} : C}
\;\textsf{(T-Case-Dep)}
$$

If unification is *stuck* for some constructor, the `case` has no type:
the program is refused (`IndexUnificationStuck`, "cannot tell whether
this pattern applies"). The refined context `Γ_c` is `Γ, ȳ` with each
variable unification solved turned into a variable *with a definition*
(its solution), and `σ_c` the substitution of those solutions
(`unify_indices`, `compiler/idyllic-typecheck/src/matching.rs:1770`). So in
the `Cons` alternative of a `case` on `xs : Vec n a`, `n` is defined as
`S m` for the tail's `m`, and the goal `Vec (plus n k) a` is
`Vec (S (plus m k)) a` there.

`Bool` is eliminated the same way, by `T-Case` and `T-Case-Dep` with the
two constructors `True` and `False` of no arguments.

**7.7.3 The type of a `case`.** When the alternatives' types differ only
by what each alternative's refinement teaches, the `case` is noted with
its type, `⟨Has(C)⟩ case …` (§6.3.13): `case b of {True → 3; False →
"no"} : Of b` where `Of True = Int` and `Of False = String` (large
elimination: a `case`, or a recursive definition by one, may compute a
type).

**7.7.4 Matching on erased values.** A scrutinee whose grade is `0` is
not there at run time. It may be eliminated only when its type leaves it
**at most one** constructor it could be (every other constructor's
`inst` is absurd); the `case` is then noted `⟨Forced⟩` and takes that
alternative (or none) without looking. That it really is that constructor
rests on every erased term being pure and therefore total (§7.12). A
`case` on an erased value with two possible constructors uses it, which
§8 refuses ("b has grade 0, but is used once"). (`split`,
`matching.rs:1434`.)

**7.7.5 Absurd elimination.** A `case` with no alternatives on a value
whose type no constructor can build is well typed at any type, by
`T-Case`/`T-Case-Dep` with every constructor absurd. `data Void` has no
constructors, so `case v of {}` has every type for `v : Void`.

## 7.8 Dependent pattern matching

Definitions by equations and `case` expressions with nested patterns are
elaborated to the case trees of §7.7 by the match compiler of Cockx &
Abel, *Elaborating Dependent (Co)pattern Matching* (ICFP 2018)
(`compiler/idyllic-typecheck/src/matching.rs`; IdyllBoot's port in
`IdyllBoot/src/Elab.idl`). This section fixes what that compilation must
accept and refuse; §11 gives the surface forms (guards, `where`, `with`
and views, `@match_pattern`, as-patterns).

**7.8.1 Problems.** An equation (or alternative) is a *problem*: its
patterns, each with what it is matched against, a slot of the context or
a value unification worked out. A definition is the list of its problems
in order, matched against its arguments. The first problem decides each
step:

- **intro**: while it has patterns left over, the goal must be a function
  type (or, for a projection pattern `.d`, a codata type: a *result split*,
  §7.11); its argument is bound and every problem's next pattern is
  matched against it;
- **done**: once each of its patterns is a variable, or a constructor or
  literal that agrees with what it is matched against, it wins: its
  right-hand side is checked against the goal, its pattern variables
  naming what they matched (a name in a pattern is another name for a
  slot, not a new variable, so its uses are that slot's);
- a constructor or literal that disagrees drops the problem from this
  branch;
- **split**: a constructor pattern matched against a bound variable `z`
  branches the tree: a `case` on `z` (`T-Case-Dep`), with, for each
  constructor whose instantiation is not absurd, a branch in which every
  problem is refined by the solution; a literal pattern on a variable of a
  type other than `Bool` branches on a test (§7.8.6).

**7.8.2 Variables of a split.** The variables of an alternative have the
grade of the constructor's binder times the scrutinee's grade (§8): fields
of a linear value are linear, fields of an erased value erased.

**7.8.3 Unifying indices.** `Γ ⊢ E ⇒ U` solves a list of equations `E`
for the **bound variables** of `Γ` (those without a definition), giving
`U`: a refinement `(Γ′, σ)`, `⊥` (absurd), or *stuck*. Unlike conversion,
which holds variables fixed, this treats them as unknowns. The equations
are taken in order; before each is looked at, both sides are normalised
under the substitution found so far. In the rules, `x` and `y` are bound
variables of `Γ`, and `M ≐ N, E` is the list with `M ≐ N` first.

$$
\dfrac{}{\Gamma \vdash \cdot \Rightarrow (\Gamma, \mathrm{id})}\;\textsf{(T-Unify-Done)}
\qquad
\dfrac{\Gamma \vdash E \Rightarrow U}{\Gamma \vdash x \doteq x, E \Rightarrow U}\;\textsf{(T-Unify-Delete)}
$$

$$
\dfrac{x \notin \mathrm{fv}(N) \qquad \Gamma[x := N] \vdash E[N/x] \Rightarrow U}
      {\Gamma \vdash x \doteq N, E \Rightarrow U \circ [N/x]}
\;\textsf{(T-Unify-Solve)}
$$

$$
\dfrac{x\ \text{occurs rigidly in}\ N,\; N \ne x}
      {\Gamma \vdash x \doteq N, E \Rightarrow \bot}
\;\textsf{(T-Unify-Cycle)}
\qquad
\dfrac{x \in \mathrm{fv}(N),\ \text{not rigidly}}
      {\Gamma \vdash x \doteq N, E \Rightarrow \mathit{stuck}}
\;\textsf{(T-Unify-Occurs)}
$$

$$
\dfrac{\Gamma \vdash \bar{M} \doteq \bar{N}, E \Rightarrow U}
      {\Gamma \vdash c\;\bar{M} \doteq c\;\bar{N}, E \Rightarrow U}
\;\textsf{(T-Unify-Inj)}
\qquad
\dfrac{c \ne c'}{\Gamma \vdash c\;\bar{M} \doteq c'\;\bar{N}, E \Rightarrow \bot}
\;\textsf{(T-Unify-Conflict)}
\qquad
\dfrac{\mathit{lit} \ne \mathit{lit}'}{\Gamma \vdash \mathit{lit} \doteq \mathit{lit}', E \Rightarrow \bot}
\;\textsf{(T-Unify-Lit)}
$$

$$
\dfrac{M, N\ \text{fit no rule above} \qquad \Gamma \vdash M \equiv N \qquad \Gamma \vdash E \Rightarrow U}
      {\Gamma \vdash M \doteq N, E \Rightarrow U}
\;\textsf{(T-Unify-Conv)}
\qquad
\dfrac{M, N\ \text{fit no rule above} \qquad \Gamma \nvdash M \equiv N}
      {\Gamma \vdash M \doteq N, E \Rightarrow \mathit{stuck}}
\;\textsf{(T-Unify-Stuck)}
$$

- `T-Unify-Solve` applies symmetrically (`N ≐ x`). `U ∘ [N/x]` is
  `(Γ′, σ ∘ [N/x])` when `U` is the refinement `(Γ′, σ)`, and `U` itself
  when it is `⊥` or stuck. `Γ[x := N]` gives `x` the definition `N`. When
  both sides are variables, the one bound **later** is solved with the
  earlier one (the earlier is more likely to have been named). The
  substitution is kept idempotent.
- `x` *occurs rigidly* in `N` (`T-Unify-Cycle`) when `N` is `x` under at
  least one constructor application, reached through constructor
  arguments alone, or is a natural-number sum with a constant above `0` and
  `x` among its atoms (`x ≐ x + 1` has no solution, `x ≐ x + y` has one).
  An occurrence anywhere else (under a function call) leaves the equation
  stuck (`T-Unify-Occurs`).
- On a type of natural numbers (§6.6.4) the two sides are first taken to
  sum normal form and what they have in common cancelled (**T-Unify-Nat**):
  if nothing is left the equation is deleted; if one side is `0` and the
  other has a constant above `0`, the result is `⊥`; if one side is `0`
  and the other's atoms are all bound variables, each is unified with
  `0`; if one side is a lone variable atom, it is unified with the other
  side; otherwise `T-Unify-Conv`/`T-Unify-Stuck` decide.
- Deletion of a variable unified with itself, and of any convertible
  equation, is always allowed: **axiom K holds** (Idyll is not a theory
  "without K"). Equations are homogeneous: no type is compared beside them.
- In `inst(c, P̄, Ī), z ≐ c ȳ`, the equations are the type's arguments
  (parameters, then indices) paired with those of `c`'s result, then the
  scrutinee with `c ȳ` (`instantiate`, `matching.rs:1618`).

**Example.** For `head : Vec (S n) a → a`, splitting the argument on
`Nil : Vec Z a` gives `S n ≐ Z`: `T-Unify-Conflict`, so no `Nil` branch is
needed. For `Eq (times n m) (times m n)` and `Refl : Eq x x`, the
equations `times n m ≐ x, times m n ≐ x` solve `x` and leave
`times n m ≐ times m n`, which is neither convertible nor of a solvable
shape: stuck, refused.

**7.8.4 Dot patterns.** A dot pattern `.e` stands where matching has
worked out what must be. Once the case is known, `e` is checked against
the slot's type and must be convertible with what unification found
(`DotMismatch`: "matching has worked out that this is n, not S n").

**7.8.5 Impossible clauses.** An equation `f p̄ impossible` asserts that
no value matches `p̄`: every branch it reaches must be one that
unification found absurd, and otherwise it is refused (`NotImpossible`).
An equation with a right-hand side that no branch reaches is **accepted
with a warning** (§11.12.7): *unreachable* if an earlier equation won
wherever it was still in the running (`UnreachableClause`), and
*impossible*, to be written so, if none did (`ImpossibleClause`). Its
right-hand side is **not checked**: an ill-typed right-hand side of an
unreachable equation is accepted [D-7.8]. Equations must all have the same number
of explicit patterns (`ClauseArity`, an error).

**7.8.6 Literal patterns.** A literal pattern on a variable `z` of type
`Int`, `String`, `Char`, a sized integer or a float branches on a `Bool`
test: `case (z == lit) of {True → …; False → …}`, where `==` is `IntEq` for
`Int`, the type's own native equality for sized integers and floats,
`stringCompare z lit` compared with `0` for strings, and `charCode z`
compared with the code point for characters. In the `True` branch `z ≐
lit` is unified as usual (so a type indexed by an `Int` learns it); the
`False` branch keeps every problem that does not want that literal there.
Literals of an infinite type never cover it: an equation with a variable
or wildcard is needed (§7.9).

## 7.9 Coverage

**7.9.1 What is required.** Every `case` and every definition by
equations must cover every value: the case tree must be complete, each of
its leaves either the right-hand side of a winning problem or an absurd
elimination.

**7.9.2 Absurd leaves.** When no problem is left for a branch, the branch
is absurd if one of the bound variables in scope (matched arguments and
the variables splitting made, from the first matched argument on) has a
data type every constructor of which unifies absurdly
(`empty_split`, `matching.rs:1694`); the leaf is then `case z of {}` (noted
`Forced` if `z` is erased). Otherwise the case is **missing** and the
program is refused (`MissingCases`), the error naming it as the patterns
that would match it ("missing: Nil", "missing: True False").

**7.9.3 Determinism.** Coverage depends only on which constructors
unification finds absurd, decided once the declaration is closed (§7.14);
nothing learned later about a type makes two constructors the same.

**7.9.4 Codata.** A `cocase`, or a definition by copatterns, must define
every destructor of its type (`MissingDestructors`, §7.11).

## 7.10 Recursive definitions and termination

**7.10.1 Recursive groups.** The members of a recursive group must each
have a signature. While the group is checked they are constants that do
not unfold (`T-Sig-Rec`, §6.10); conversion cannot look into them. Once
the group is checked and *closed* (§7.14), the termination checker judges
it, and its status is set (§6.7.4).

**7.10.2 The calls of a group.** The checker looks for the group's calls
in each member's body made normal, with metavariables solved and the
definitions it uses put in place, so that a call made through a local
function or through a function given to another is seen; what is
computed and thrown away (`let u = f n in 3`, `const 3 (f n)`) is kept
beside what it gives; a recursive definition already seen to terminate is
not unfolded on arguments made only of literals; and a recursion nested
inside another definition is given what it mentions of what is around
it, so that a call of the outer group through it is seen
(`compiler/idyllic-typecheck/src/judging.rs`). Each call `g Ā` found in
`f`'s body, under the `case`s and tests it is under, is summarised.

**7.10.3 Slots and summaries.** A definition `f` of arity `n` (§7.5.3)
has **slots**, the quantities whose decrease is looked for:

- `Param(i)` for each parameter `i`, ordered by *being taken apart*;
- for each `Int` parameter `i`: `Down(i)` (its value, counted down),
  `Up(i)` (counted up to a number) and, when `n ≤ 12`, `Gap(j, i)` for each
  other parameter `j` (the difference `j − i`, counted up to `j`);
- `Obs`: how many more times what `f` gives will be observed (§7.11.4).

A call's **summary** maps each slot of the callee to at most one slot of
the caller with a relation `Same` or `Smaller` (or nothing, unknown):

- `Param(k) ↦ (Param(i), Same)` when the argument is the caller's `i`-th
  parameter unchanged; `↦ (Param(i), Smaller)` when it is a variable some
  split took out of that parameter (a field of a constructor matched
  against it, at any depth).
- `Down(k) ↦ (Down(i), Smaller)` when the argument is `pᵢ − c` (`c ≥ 1` a
  literal) under a test known in that branch that `pᵢ > a` (or `≥`) for a
  literal `a`, provided the least value the test allows, minus `c`, is
  an `Int` (no wrap); `↦ (Down(i), Same)` for `pᵢ` itself.
- `Up(k) ↦ (Up(i), Smaller)` when the argument is `pᵢ + c` (or `c + pᵢ`,
  `c ≥ 1`) under a test that `pᵢ < a` (or `≤`) for a literal `a`, provided
  the largest value the test allows, plus `c`, is an `Int`.
- `Gap(j, k) ↦ (Gap(j′, i), Smaller)` when the argument for `k` is `pᵢ + 1`,
  the argument for `j` is the caller's `p_{j′}` unchanged, and a test says
  **strictly** that `pᵢ < p_{j′}`. (A step of more than `1`, or a test
  `≤`, may go past the largest `Int` and wrap.)
- `Obs ↦ (Obs, Smaller)` when the call is made at a credit above `0`,
  `↦ (Obs, Same)` at credit `0` (§7.11.4).

A **test** is an application of `IntLt` (`a < b`), or a `case` on a test
whose two alternatives are the literals `True` and `False` in either
order (which is how `<=`, `>` and `>=` elaborate); each branch of a
`case` on a test knows the fact its outcome says (`a < b`, or `b ≤ a`).
`==` gives no fact.
Up and down are separate measures: a loop that counts down and then up
does not terminate. `f 0 = …; f n = f (n − 1)` is not seen to terminate
(it does not, for a negative `n`). (`Walk`, `summary`, `stepped`,
`below_by`, `above_by`, `under_param_by`,
`compiler/idyllic-typecheck/src/termination.rs:750–960`;
`IdyllBoot/src/Termination.idl:585–845`.)

**Natural numbers counted down.** A variable is **known to be of** a type
`D` of natural numbers (§6.6.4, Std's `Nat` or a program's own) when it is
a parameter whose lambda's note gives its type as `D`, or the field of
`D`'s successor matched in a `case`. Such a variable `x` gets a fact
from any test of a `case` whose alternatives are `True` and `False`,
whatever the test is: the test is computed with `x` each number of `D`
from the least a fact already gives (`0` at first) up, with every other
variable standing for itself, and a call of a trait's method at an
instance that is a record written out made that field of it (so `==`,
`>` and `!=` compute as their instances say). Where it gives the same
`Bool` `b` for each of them up to `k − 1`, `k` being at most the least
plus `4`, the branch for the other `Bool` knows that `x ≥ k`. A test that
gives a `Bool` whatever `x` is says nothing of `x`.

Then `Param(k) ↦ (Param(i), Smaller)` also when the argument is no
variable split out of a parameter, a fact says that `x ≥ c` (`c ≥ 1`) for
an `x` that is `pᵢ` or a piece of it, and the argument, computed with `x`
standing for `c` more than a new variable `y` (`S (S y)` for `c = 2`),
comes to `y` plus less than `c`. So `i − 1` is smaller than `i` where
`i == 0` is `False`, or `i > 0` or `i != 0` is `True`; `pred i` is too;
and so is `i − 2` where `i < 2` is `False`. The test and the subtraction
are computed, not trusted, so a program's own count down is seen as Std's
is. `f n = f (n − 1)`, with no test, is not seen to terminate: `0 − 1` is
`0`. (`nat_floors`, `nat_smaller`, `nat_params`,
`compiler/idyllic-typecheck/src/termination.rs`; IdyllBoot does not yet
do this [D-7.9].)

**7.10.4 The size-change test.** Summaries compose: following a call
`f → g` with `G₁` and then `g → h` with `G₂` gives `f → h` with
`G₂ ∘ G₁`, mapping a slot of `h` to the slot of `f` its source's source
is, `Smaller` if either step was. The group **terminates** when, in the
closure of its calls under composition, every summary `G : f → f` from a
member to itself has a slot `s` and a `k ≥ 1` with
`Gᵏ(s) = (s, Smaller)`: going round that way again and again, some slot
comes back to itself smaller (Lee, Jones & Ben-Amram's size-change
principle, as Agda uses it; `terminates`, `shrinks_round`,
`termination.rs:1201`, `1284`). Calls between different strongly
connected sets of members are not loops and are ignored. This accepts
structural recursion on any argument, mutual recursion, lexicographic
descent (Ackermann's function), and bounded counting on `Int`s.

**7.10.5 Following.** A group not seen to terminate is looked at again
with what it calls gone into: a call passed to a function of another
group (`map size kids`) and an instance's methods (`compiler/idyllic-typecheck/src/follow.rs`).
A group seen to terminate only so is accepted, but stays **opaque**.

**7.10.6 What is required.** After judging:

- a top-level group seen to terminate by §7.10.4 (with nothing unknown in
  it, and not only by following) becomes **transparent**;
- a group nested under a binder never unfolds, whatever is found [D-7.7];
- a member of a group not seen to terminate must **declare `Div`**: its
  type, after as many arrows as its arity, must have `Div` in the row of a
  codomain at or after that point (`declares_div`,
  `compiler/idyllic-typecheck/src/elab.rs:2109`). Otherwise the program is
  refused (`MayNotTerminate`: "f may not terminate") [D-7.6], the error saying
  whether an `Int` was counted with no test, or past the end of `Int`, or
  a natural number counted down with no test that it is not zero (where
  it says to match on the successor, or to test for zero first).
  A recursive definition of arity `0` cannot declare `Div` [D-7.2];
- a call that runs only inside a lambda or a `cocase` method whose own
  type says `! Div` (`tail : () → Stream ! Div`) is left out of the
  judgment of its group (it runs only where `Div` is allowed); a group
  that ends without those calls is accepted, but opaque;
- an instance's methods are held to the same, the error being
  `InstanceMayNotTerminate`; a trait method that may not end says `! Div`
  in the trait;
- recursion that goes round through more than one group (a top-level `f`
  calling a local `h` that calls `f`) is judged once the outer definition
  is closed, each definition taken as a function of what is around it
  (`judge_nested`, `compiler/idyllic-typecheck/src/closing.rs`).

A program with a `Div` definition still runs; `Div` is an effect (§9),
which spreads to whatever calls it, and which no type may have
(§7.12).

**7.10.7 `@terminating`.** A definition marked `@terminating` is taken to
terminate without any check: no error is reported for it and it needs no
`Div`. It is **vouched**: it never unfolds in conversion. A local
definition, in a `let` or a `where`, may be marked too (§4.3), and is
vouched for in the same way, and as at the top level it vouches for that
definition alone: the definitions around it, and the other definitions of
its block, are judged as §7.10.6 says. Nothing checks
the promise: a `@terminating` definition that loops is a pure term that
does not terminate, which breaks the guarantees of §7.12 and
Conjecture 7.15.2 [D-7.3].

## 7.11 Codata

**7.11.1 Formation.** A codata type is a constant at its kind
`Δ_P → Type ℓ` (§6.7.6, §6.8.3), and each destructor a constant at its
type `{Δ_P}^{0} → (self :^{s} K x̄_P) → B_d`.

**7.11.2 Introduction.**

$$
\dfrac{\text{the destructors of } K \text{ are } d_1, \dots, d_n
       \qquad \Gamma \vdash M_j : B_{d_j}[\bar{P}/\bar{x}_P,\; \mathsf{cocase}\{\overline{d \to M}\}/\mathit{self}]
       \;\;(\text{each } j)}
      {\Gamma \vdash \mathsf{cocase}\,\{d_1 \to M_1; \dots; d_n \to M_n\} : K\;\bar{P}}
\;\textsf{(T-Cocase)}
$$

A method whose destructor takes arguments is a lambda (`T-Lam`); a later
destructor's type may mention earlier observations of `self`, which in
the method are the corresponding methods' values (`Eq-Proj`). A
`cocase` missing a destructor is refused (`MissingDestructors`); a codata
type with no destructors has one value, `cocase {}`. Methods are counted
as the branches of a `case` are (§8).

**7.11.3 Elimination.**

$$
\dfrac{\Gamma \vdash M : K\;\bar{P} \qquad (d : \{\Delta_P\} \to (\mathit{self} : K\;\bar{x}_P) \to B_d) \in \Sigma}
      {\Gamma \vdash M.d : B_d[\bar{P}/\bar{x}_P, M/\mathit{self}]}
\;\textsf{(T-Proj)}
$$

If `B_d` is a computation type, observing is a computation with its
effects, which are the observer's (§9).

**7.11.4 Productivity.** A recursive definition that builds codata need
not terminate; it must be *productive*: each observation answered in
finitely many steps. The termination test's `Obs` slot measures it. The
walk of a body keeps a **credit** where what a term gives is what the
definition gives: `0` at the top, one more inside a `cocase` method (or a
result split), one less under a projection, kept through `case`
alternatives, `let` bodies, lambdas and constructor fields, and none (not
known) in an argument to anything else or a `case`'s scrutinee. A call at
credit above `0` makes `Obs` smaller, at `0` keeps it the same. So
`(nats n).Tail = nats (n + 1)` and `ones = cocase {Head → 1; Tail → ones}`
are accepted, and `bad.Head = bad.Head` and
`(skip n).Tail = (skip (n + 1)).Tail` are refused (`Counted::Observed`: "no
round calls it under more destructors than observe what it gives").
Rounds that observe may mix with rounds that make an argument smaller. A
productive group is transparent and unfolds only under a projection it
has a method for (§7.5.3). Productivity through a function that is not a
constructor (`Tail → smap f nats`) is not seen.

## 7.12 Types are total

**7.12.1 The principle.** Everything the types see, and everything
erased, is pure, and every pure term terminates and does not fail
(Conjecture 7.15.2). A type is checked by computing it: a type with `Div`
might never finish being checked, a type with another effect would not be
the same type twice, and an erased proof is trusted without being looked
at (§7.7.4).

**7.12.2 Purity requirements.** Each is refused with the error given:

1. **A type must be pure.** Every term used as a type (the type of a
   binder, a signature, an annotation, a type argument that is a type)
   must have the empty row (`ImpureType`: "a type must be pure").
2. **Dependent arguments are pure.** In `T-App`, when the codomain
   mentions the bound variable, the argument must be pure
   (`ImpureArgument`).
3. **Erased arguments are pure.** In `T-App`, when the parameter's grade
   is `0`, the argument must be pure (`ImpureArgument`: "an erased
   argument must be pure").
4. **Effectful `let`s are opaque.** `T-Let-Eff`: the variable has no value
   in the types, and the body's type may not mention it
   (`EffectfulLetEscapes`).
5. **Effectful definitions are computations.** A top-level definition
   whose right-hand side has effects has a type `A ! ε` and is computed
   once, before what uses it; a use of it has its effects, so it is never
   a value a type may mention (§9).
6. **Failure is an effect.** A pure term must not fail: a native that
   can fail with a value of any type has an effect saying so
   (`Std.Collections.Array.getOrAbort` has `Abort`) or takes a proof that
   it will not (`arrayAt`, wrapped as `atProved`). Exceptions:
   `Int` division and remainder by zero and `arraySet` out of bounds stop
   the program though they are pure; their types (`Int`, an array) are
   inhabited anyway, so stopping proves nothing that was not so [D-7.4].

**7.12.3 Why it matters.** An erased argument of type `Eq n m` is
certainly `Refl`, because only total code can make one; so a function
may match on it without the proof being there at run time (`cast Refl v
= v` at `(p : [0] Eq n m)`).

## 7.13 Erasure

What a program computes (§12) never depends on the terms below, which
are **irrelevant** and erased before run time (`idyll-eval/src/lib.rs`,
module documentation; §14):

- every type: universes, primitive types, function types, box types,
  computation types, data and codata type constants and their
  applications, and anything a type is applied to;
- grades and effect rows (terms of type `Grade` and `Effect`);
- every argument noted `Erased`: the argument of every grade-`0`
  parameter (every implicit type argument among them) and the contents of
  a grade-`0` box; such an argument is never evaluated, so one that would
  loop does no harm;
- the parameters and implicit arguments a constructor is applied to, the
  parameters a destructor is applied to, and the implicit arguments an
  operation clause erases;
- the scrutinee of a `Forced` `case`, whose alternative's variables are
  all erased.

A variable of grade `0` is never used at run time (§8 checks it), so
erasing it is sound. That an erased value of a type with one possible
constructor *is* that constructor rests on §7.12.

## 7.14 Metavariables and closing

**7.14.1 Metavariables in Core.** Elaboration (§11) invents
metavariables for what it was not told and solves them by unification
(Miller's pattern fragment, with pruning). A metavariable made in context
`Γ` is a closed term applied to the variables of `Γ`; its solution is a
closed term `λx̄. M`, so substituting it never captures. A program's Core
may mention only **solved** metavariables, each standing for its solution:

$$
\dfrac{?m := M}{\Gamma \vdash\, ?m \equiv M}\;\textsf{(Eq-Meta)}
$$

Reading a term back expands them (zonking). A metavariable left unsolved at the end of its declaration is
an error (`report_unsolved_metas`).

**7.14.2 Universe and kind of solutions.** A metavariable that must be a
type of `Type ℓ` may not be solved with a type of a larger universe
(`UniverseTooLarge`, `universe_violation`,
`compiler/idyllic-typecheck/src/unify.rs:675`); a row variable of kind
`Effect` may not be solved with a row holding an operation that may be
resumed more than once (§9). These are the only ways two sides of an
equation can differ in type; unification otherwise compares like with
like.

**7.14.3 Closing a declaration.** Everything a declaration leaves open
(a metavariable, a search, a number of unknown type, a postponed
equation) is settled or reported at the end of that declaration, before
anything after it is checked (`compiler/idyllic-typecheck/src/closing.rs`).
What judges a declaration as it is runs only then: strict positivity and
the size of fields (§6.8, §6.9), termination (§7.10), the universes and
rows of solutions (§7.14.2), and linearity (§8). So what a later
declaration says never changes what an earlier one means.

## 7.15 Soundness

The following are conjectures: no proof exists. The reduction relation
`M ⟶ M′` is §12.4, and §12.10 restates these with the dynamic side and
lists where the known holes break them. They are stated so that a
counterexample is recognisable as a bug.

**Conjecture 7.15.1 (Subject reduction).** If `⊢ Σ`, `Γ ⊢ M : A ! ε` and
`M ⟶ M′` (§12), then `Γ ⊢ M′ : A ! ε′` for some `ε′ ⊆ ε`.

**Conjecture 7.15.2 (Normalisation and canonicity of the pure fragment).**
If `⊢ Σ`, `Σ` has no `vouched` definition, and `· ⊢ M : A` (the empty
row), then evaluating `M` (§12) terminates, without stopping the program
except by `Int` division or remainder by zero or `arraySet` out of bounds
[D-7.4], and gives a value; if `A` is a data type `D P̄ Ī`, the value is a
constructor of `D` applied to values.

**Conjecture 7.15.3 (Consistency).** Under the hypotheses of 7.15.2, no
closed pure term has a type with no constructors (`Void`), and conversion
(§7.5) is decidable.

**Conjecture 7.15.4 (Progress).** If `⊢ Σ` and `· ⊢ M : A ! ε` with every
effect of `ε` handled by the runtime (§9), then `M` is a value or can take
a step (§12), or performs an operation of `ε`.

**7.15.5 Known holes.** The following accepted programs break the
guarantees above. Each is a divergence:

- `@terminating` on a definition that does not terminate gives a pure
  non-terminating term, and with an erased elimination of `Void` a type
  confusion at run time [D-7.3].
- A linear value captured by a closure that may be called more than once
  is used more than once; this is §8's [D-7.5], which the Rust compiler
  refuses (call-once functions) and IdyllBoot does not. The Rust compiler
  still accepts such a function held where an `@many` operation may resume
  the rest twice (README "Known gaps"), though E-LinMany (§9.12) refuses the
  value it holds there.
- Pure division by zero and `arraySet` out of bounds stop the program
  [D-7.4].

Of the holes the type-checker audit of 2026-12 found, TC-4 is the
closure above. The others (TC-1: an overloaded name whose
choice was deferred lost its usage and effects; TC-2: a handler caught a
row variable's operations at the wrong type; TC-3: data types holding a
`Ref` were covariant; TC-5, TC-6: linear values passed through an `@many`
resumption, a type-valued parameter or an existential field; TC-7: `Int`
measures ignored wrap-around; TC-8: an auto argument found from a local
binder was not charged) are refused by the Rust compiler at the commit
this chapter describes: each audit program was re-run for this chapter.
IdyllBoot was not re-checked.

## Sources

- `compiler/idyllic-typecheck/src/lib.rs` (module documentation, error
  kinds, `Ctx`, `Checker`), `elab.rs` (function types, `let`, data
  declarations, `declares_div`), `eval.rs` (evaluation, forcing,
  `reduce_prim`, read-back, rows), `unify.rs` (conversion, subtyping,
  pattern unification, universe checks), `value.rs`, `matching.rs` (match
  compiler, `split`, `instantiate`, `unify_indices`, `empty_split`),
  `work.rs` (limits), `termination.rs` (size-change test, `Int` measures, productivity,
  unfolding), `judging.rs`, `follow.rs`, `closing.rs`, `nats.rs`,
  `positivity.rs`, `typer.rs`.
- `IdyllBoot/src/Unify.idl` (`subtype`, `unify`), `Eval.idl`,
  `Elab.idl` (`declaresDiv`, matching), `Termination.idl`, `Datas.idl`,
  `Positivity.idl`.
- `idyll-eval/src/lib.rs` (erasure).
- `TUTORIAL.md`: "Types are values too", "Dependent types", "Recursion",
  "Data types", "What a data type may hold", "Coverage", "Fields keep
  their grade", "Indexed families", "Matching teaches the types",
  "Computing in types", "Proofs", "Impossible cases and dot patterns",
  "Codata and copatterns", "Div", "Types are total".
- `docs/CODATA.md`; `README.md` ("Known gaps"); the type-checker audit
  notes of 2026-12 (`audit/typecheck.md` in the project's task notes),
  each finding re-run against the built `idyll`.
- Lee, Jones & Ben-Amram, *The size-change principle for program
  termination* (POPL 2001); Cockx & Abel, *Elaborating dependent
  (co)pattern matching* (ICFP 2018).
