# 12. Dynamic semantics

**Status: draft.** The style of this chapter was decided by Chris on
2026-12-29: the normative dynamic semantics of Idyll is a **small-step
operational semantics on Core** ([semantics-choice.md](semantics-choice.md)).

Chapter 6 defines Core and chapters 7–10 say which Core terms are well
typed. This chapter says what a well-typed Core program **computes**: how
it is erased (§12.2), the values and evaluation contexts of the erased
language (§12.3), the reduction relation `⟶` (§12.4), how a program meets
the world and how it ends (§12.5), what linear in-place update may and may
not change (§12.6), the reference machine whose transitions are the unit of
every step budget (§12.7), that the reference interpreter implements `⟶`
and what Glade and Silo must agree with (§12.8), threads, channels and
transactions (§12.9), and the soundness properties the implementations are
held to (§12.10).

## 12.1 Overview and conformance

### 12.1.1 What this chapter defines

The meaning of a surface program is the meaning of the Core it elaborates
to (§11). The meaning of a Core program `P` in a world `W` is the set of
its **observable outcomes** (§12.5.4): what it writes to standard output
and standard error, in order, and how it ends: with a value, by `exit`
with a status, stopped by an error of its own, or not at all.

$$
P \;\xrightarrow{\;\lfloor\cdot\rfloor\;}\; \lfloor P\rfloor[\rho_0]
  \;\xrightarrow{\;\longrightarrow^{*}\ \text{with } W\;}\; \text{outcome}
$$

1. **Erasure** (§12.2) translates a typed Core term `M` to a *runtime
   term* `⌊M⌋`, removing what is never computed: types, grades, rows,
   arguments and box contents of grade `0`, and notes.
2. **Reduction** (§12.4), `⟨t, σ⟩ ⟶ ⟨t′, σ′⟩`, rewrites a runtime term
   `t` with a store `σ` one step at a time: call by value, left to right,
   with deep handlers that capture their continuation as an evaluation
   context.
3. **The world** (§12.5) answers the operations no handler of the program
   takes: these steps are labelled with the operation and its answer.

### 12.1.2 Two relations, and which is normative for what

| Relation | Written | Normative for |
| --- | --- | --- |
| Reduction (§12.4, §12.9) | `⟨t, σ⟩ ⟶ ⟨t′, σ′⟩`, `C —α→ C′` | what every program computes, prints and how it ends |
| The reference machine (§12.7) | `S ↦ S′` | **only** what a step is: every step count and step budget of this specification (§12.7.4, §13.7.5) |

The two agree (Theorem 12.8.1): a machine run and a reduction sequence from
the same program reach the same outcome. A program's meaning never
depends on how many machine steps it takes, except where a budget is
counted in them: a macro or derive run at compile time (§13.1.3) and a
test that gives the reference interpreter a budget (§12.7.5).

### 12.1.3 Conformance

**Requirement 12.1.3.1.** For every program `P` accepted by chapters 2–11
and every world `W`, a conforming implementation must produce, when it runs
`P` in `W`, one of the observable outcomes this chapter gives `P` in `W`,
with the exceptions of §14.16.2 (wording of a stop's message, resources,
a run that does not end compared with one cut short).

For a program without threads (§12.9) and with a deterministic world the
outcome is unique (Proposition 12.4.9.1). The reference interpreter
`idyll-eval` implements this chapter for the single-threaded fragment
(§12.8); Glade and Silo implement it for the whole language (§12.8.3,
§14.16).

### 12.1.4 Judgments of this chapter

| Judgment | Reading | Section |
| --- | --- | --- |
| `⌊M⌋ = t` | `t` is the erasure of the Core term `M` | §12.2 |
| `ev(v)` | applying the value `v` evaluates its argument | §12.3.3 |
| `E ⊬ op` | no handler in the context `E` has a clause for `op` | §12.3.4 |
| `⟨t, σ⟩ ⟶ ⟨t′, σ′⟩` | one step of reduction | §12.4 |
| `⟨t, σ⟩ ⟶ stop m`, `⟨t, σ⟩ ⟶ exit n` | a step that ends the program | §12.4, §12.5 |
| `C —op(ā)▷r→ C′` | a step at which the world answers `op` | §12.5.1 |
| `w —op(ā)/r→ w′` | the world, given `op(ā)`, answers `r` | §12.5.1 |
| `S ↦ S′` | one transition of the reference machine | §12.7 |
| `𝒞 ⟹ 𝒞′` | one step of a configuration of threads | §12.9 |

### 12.1.5 Notation

`t, u, s` range over runtime terms; `v, w` over runtime values; `E` over
evaluation contexts; `σ` over stores; `ℓ` over store locations; `m` over
messages (strings, informative, §14.11.2); `n` over integers. `t[v/x]` is
capture-avoiding substitution (§6.5.2), and `t[v̄/x̄]` simultaneous
substitution. `•` is the erased value. `σ[ℓ ↦ c]` is `σ` with `ℓ` mapped to
`c`; `ℓ # σ` says `ℓ` is fresh for `σ`. Constants are named as in §6.2:
`c` constructors, `op` operations, `d` destructors, `f` recursive
definitions, and `n` (in a native's position) natives.

For a constant, its counts (read from the signature, §6.7):

| Count | Is | In `idyll-eval` |
| --- | --- | --- |
| `π_c`, `φ_c` | a constructor's implicit arguments (parameters and its own), and its fields | `CtorInfo.params`, `CtorInfo.fields` |
| `ε_op`, `α_op` | an operation's erased arguments (its effect's parameters, then its own implicits), and the arguments it takes | `OpInfo.erased`, `OpInfo.arity` |
| `many(op)` | whether `op` is `@many` (§9.12) | `OpInfo.many` |
| `π_n`, `α_n`, `ψ_n` | a native's erased type parameters, its arguments, and its proofs (`arrayAt`'s) | `NativeInfo.params`, `Native::arity`, `Native::proofs` |
| `π_d` | the parameters of a destructor's codata type | `DtorInfo.params` |
| `lvl_f`, `M_f` | the length of the context a recursive definition was defined in, and its body | `RecDef.lvl`, `RecDef.core` |

## 12.2 Erasure

### 12.2.1 Runtime terms

The **runtime terms** are what is left of Core once everything that is
never computed is gone, and the forms reduction makes:

```
t ::= x                                   (* a variable *)
    | '•'                                 (* the erased value *)
    | LIT                                 (* a literal, §6.3.3 *)
    | p '(' v* ')'                        (* a primitive given fewer than 2 arguments, §6.3.4 *)
    | c '^' k '(' v* ')'                  (* a constructor given k arguments, holding its fields so far *)
    | op '^' k '(' v* ')'                 (* an operation given k arguments, holding the non-erased ones *)
    | n '^' k '(' v* ')'                  (* a native given k arguments, holding the non-erased ones *)
    | d '^' k                             (* a destructor given k of its type's parameters *)
    | f '⟨' t* '⟩'                        (* a recursive definition, with its context's values *)
    | 'λ' x '.' t
    | t t
    | 'let' x '=' t 'in' t
    | 'case' t 'of' '{' alt* '}'
    | '[' t ']' | 'unbox' t
    | 'handle' t 'with' '{' 'return' t (';' clause)* '}'
    | 'cocase' '{' (d '→' t)* '}'
    | t '.' d
    | 'goal' NAME                         (* a goal reached, §6.3.13 *)
    | '⊥'                                 (* no computation: an error left in the term, an impossible case *)
    (* only made by reduction, never by erasure: *)
    | '#[' v* ']'                         (* an array, §12.3.1 *)
    | ℓ                                   (* a store location: a cell or a thunk *)
    | 'perform' op v*                     (* an operation performed, looking for its handler *)
    | 'memo' ℓ t                          (* a thunk being forced for the first time *)
    | 'resume' '(' E ')' '^' shot         (* a resumption: a captured context, §12.3.4 *)
alt    ::= c x* '→' t | 'True' '→' t | 'False' '→' t
clause ::= op '[' NAT ']' t               (* the operation, how many binders are erased, the body *)
shot   ::= 'many' | 'once' ℓ
```

The binders are as in Core (§6.5.1): `λ`, `let` (in its body), each
alternative (its variables, in its body). A clause's body is a nest of
lambdas: one for each of its `e` erased binders, one for each argument of
the operation, and one for the resumption (§6.3.11). A **closed** runtime
term has no free variables; every term in a configuration (§12.3.5) is
closed.

### 12.2.2 The erasure translation

`⌊M⌋` is defined on Core terms (§6.3) by these clauses, in a context whose
variables are `x₁ … x_m`, outermost first (the context of `M`, starting
with `Γ₀`'s twenty-five entries, §6.7.2). The citations are to
`idyll-eval/src/lib.rs`, which erases each term when it reaches it rather
than beforehand (§12.2.4).

| Core term `M` | `⌊M⌋` | `lib.rs` |
| --- | --- | --- |
| `Type ℓ`, a builtin type, `(x :^{r,q} A) → B`, `A [r]`, a grade term, `B ! ε`, a row | `•` | 581–590 |
| a literal `ℓit` | `ℓit` (floats by their bits, a word with its width) | 595–604 |
| a primitive `p` | `p()` | 605 |
| a variable `x` | `x` | 606–609 |
| a data type, codata type or effect constant | `•` | 611–613 (`type_constructors`) |
| a constructor `c` | `c^0()` | 614–616, 818–824 |
| an operation `op` | `op^0()` | 617–619 |
| a native `n` | `n^0()` | 620–622 |
| a destructor `d` | `d^0` | 625–627 |
| a recursive definition `f` (§6.7.4) | `f⟨x₁ … x_{lvl_f}⟩` | 629–633 (`Env::at_level`, 263–269) |
| a solved metavariable `?m := N` (§7.14) | `⌊N⌋` | 635–638 |
| `⟨Erased⟩ N` | `•`, whatever `N` is | 640 |
| `⟨Goal name⟩ N` | `goal name` | 641 |
| `⟨Forced⟩ case N of {h x̄ → N′; …}` | `⌊N′⌋[•/x̄]` (the first alternative; `N` is not looked at) | 643–650 |
| `⟨Forced⟩ case N of {}` | `⊥` | 649 |
| `⟨Forced⟩ N`, `N` not a `case` | `⌊N⌋` | 651 |
| `⟨Binds …⟩ N`, `⟨Has A⟩ N`, `⟨At p⟩ N` | `⌊N⌋` | 653 |
| `λx. N` | `λx. ⌊N⌋` | 654 |
| `N₁ N₂` | `⌊N₁⌋ ⌊N₂⌋` | 655–658 |
| `case N of {h x̄ → N′; …}` | `case ⌊N⌋ of {h x̄ → ⌊N′⌋; …}` | 659–662 |
| `let x = N in N′` | `let x = ⌊N⌋ in ⌊N′⌋` | 663–666 |
| `[N]`, `unbox N` | `[⌊N⌋]`, `unbox ⌊N⌋` | 667–674 |
| `cocase {d → N; …}` | `cocase {d → ⌊N⌋; …}` | 675 |
| `N.d` | `⌊N⌋.d` | 676–679 |
| `handle N with {return R; op [e] N′; …}` | `handle ⌊N⌋ with {return ⌊R⌋; op [e] ⌊N′⌋; …}` | 591–594 |
| `⊥err` | `⊥` | 680 |

and the **initial substitution** `ρ₀` gives `Γ₀`'s variables their values:
each of the seventeen builtin types `•`, each of the eight primitives
`p()` (`initial_env`, `lib.rs:519–523`).

**12.2.3 What is erased.** Read off the table, together with rule R-Irr
(§12.4.1):

1. every type: universes, builtin types, function, box and computation
   types, data and codata type constants and effects, and anything a type
   is applied to (`• t ⟶ •` without evaluating `t`, R-Irr);
2. grades and effect rows;
3. every term the elaborator noted `Erased` (§6.3.13): the argument of a
   parameter whose grade is the constant `0` (every implicit type argument
   among them, §8.8 item 1) and the contents of a box of constant grade `0`
   (§8.8 item 2). Such a term is never evaluated, so one that would loop,
   stop the program or take any number of steps has no effect at all;
4. the implicit arguments a constructor is applied to (its type's
   parameters and its own implicit arguments: the first `π_c`), and the
   erased type parameters a native is applied to (the first `π_n`): these
   are dropped unevaluated, by R-Irr, whatever term they are
   (`evaluates_argument`, `lib.rs:775–782`);
5. the erased binders of an operation clause (`e` of them, given `•`) and
   the variables of a constructor's implicit arguments in a `case`
   alternative (given `•`, R-Case-Con);
6. the scrutinee of a `Forced` `case`, whose alternative's variables are
   all given `•` (§7.7.4);
7. every note other than `Erased`, `Goal` and `Forced`: they never change
   the meaning of a term (§6.3.13).

The arguments given to an operation's erased parameters (`ε_op`) and to a
destructor's type parameters (`π_d`) **are** evaluated and then dropped
(R-Op-Erased, R-Dtor-Param). They are implicit arguments, which elaborate
noted `Erased` when their grade is `0` (§8.4.2) or are types, so this
evaluates nothing in a well-typed program; a conforming implementation
may drop them unevaluated (§14.8.3 does).

**Note.** A grade that is not a constant does not erase (§8.8, Note): an
argument for a parameter of grade `r`, `r` a variable, is computed even
where `r` is `0`.

### 12.2.4 Erasure is static; implementations may apply it lazily

**Proposition 12.2.4.1.** `⌊·⌋` commutes with substitution: for Core terms
`M`, `N`, `⌊M[N/x]⌋ = ⌊M⌋[⌊N⌋/x]`, the variables of `f⟨…⟩` included.
Its proof is by induction on `M`; the only clause that looks under a
binder without rebuilding it is `Forced`, which substitutes `•` for
variables, and `•` is closed.

`idyll-eval` does not translate the program first: it applies each clause
of §12.2.2 when the machine reaches the term (`eval`, `lib.rs:577–682`),
which is the same, since reduction never goes under a binder (§12.3.4). The
lowering to Cut (§14.8.3) erases statically and also drops the arguments
of item 4 where the head is a known constructor or native.

**Proposition 12.2.4.2 (static and dynamic erasure agree).** Let `t′` be
`t` with each argument `u` of an application `c^k(v̄) u` or `n^k(v̄) u`
(with `k < π_c`, resp. `k < π_n`) whose head is syntactically that
constant replaced by `•`. Then `⟨t, σ⟩` and `⟨t′, σ⟩` have the same
outcomes. (R-Irr never evaluates `u`.)

## 12.3 Values, contexts and configurations

### 12.3.1 Values

```
v ::= '•' | LIT | 'λ' x '.' t
    | p '(' v? ')'                                  (* fewer than 2 arguments *)
    | c '^' k '(' v* ')'                            (* k ≤ π_c + φ_c *)
    | op '^' k '(' v* ')'                           (* k < ε_op + α_op *)
    | n '^' k '(' v* ')'                            (* k < π_n + α_n + ψ_n *)
    | d '^' k                                       (* k ≤ π_d *)
    | '[' v ']'
    | 'cocase' '{' (d '→' t)* '}'                   (* its methods not evaluated *)
    | '#[' v* ']'
    | ℓ
    | 'resume' '(' E ')' '^' shot
```

A constructor value `c^k(v̄)` holds only its fields: `|v̄| = max(0, k −
π_c)`. When `k = π_c + φ_c` it is **saturated**, a *data value*, written
`c(v̄)` (`Value::Con`, `lib.rs:95`); otherwise it is a function waiting for
the rest (`Value::Ctor`, `lib.rs:111`). An operation and a native hold the
arguments they have been given after their erased ones (`Value::Op`,
`Value::Native`, `lib.rs:115, 120`). A `cocase`'s methods are terms, closed
by the substitutions that brought them there: nothing in them is computed
until a destructor observes them (§12.4.4). A store location is a cell
(`Ref.new`) or a thunk (`delay`, `fix`); its contents are in the store.
`#[v̄]` is an array, persistent: the natives that change one give a new one
(§12.6). A resumption holds a captured evaluation context (§12.3.4).

The values correspond one for one to `idyll-eval`'s `Value`
(`lib.rs:85–136`), closures `⟨λ.t, ρ⟩` and objects `⟨cocase, ρ⟩` read as
the term with `ρ` substituted, and `Value::Resumption(frames)` as the
context the frames make (§12.8.1). `Value::Compact` is §14.9.10's compact
region, whose size only is observable (`compactSize`, [D-14.12]); this
chapter treats `compact v` as `v` paired with a region location.

### 12.3.2 Stores

A **store** `σ` is a finite map from locations to cells:

```
cell ::= 'ref' v                     (* a mutable cell, Std.Ref *)
       | 'put' v | 'tied' v          (* a thunk not yet forced: its function of (), or of itself (fix) *)
       | 'kept' v                    (* a thunk forced: what it gave *)
       | 'fresh' | 'used'            (* whether a one-shot resumption has been resumed *)
```

`idyll-eval` keeps each cell in the value itself, shared by reference
counting (`Value::Ref`, `Value::Thunk`, `Thunk::{Put, Tied, Kept}`,
`lib.rs:124–148`), which is a store whose locations are the cells'
addresses. It keeps no `fresh`/`used` cells: see R-Resume-Used and
[D-12.1].

### 12.3.3 Which values evaluate their argument

$$
\mathsf{ev}(v) \iff v \notin \{\,\bullet\,\} \;\wedge\; \neg(v = c^{k}(\bar w) \wedge k < \pi_c) \;\wedge\; \neg(v = n^{k}(\bar w) \wedge k < \pi_n)
$$

(`evaluates_argument`, `lib.rs:775–782`). An application `v u` whose
function is a type, or a constructor or native still taking erased
arguments, does not evaluate `u` (R-Irr).

### 12.3.4 Evaluation contexts

**Call by value, left to right**: a function before its argument, an
argument before the call, a `let`'s right-hand side before its body, a
scrutinee before its alternatives, a box's contents before the box, what a
destructor observes before the observation, a handled computation inside
its handler.

```
E ::= □
    | E t                      (* the function first *)
    | v E        if ev(v)      (* then the argument *)
    | 'let' x '=' E 'in' t
    | 'case' E 'of' '{' alt* '}'
    | '[' E ']'
    | 'unbox' E
    | E '.' d
    | 'handle' E 'with' H
    | 'memo' ℓ E
```

`E[t]` is `E` with `t` in its hole. There is no context under a `λ`, in a
`cocase`'s methods, in a `case`'s alternatives, in a `let`'s body or in a
handler's clauses: nothing there is computed until reduction brings it out.
Constructor fields are arguments of a constructor value, so they are
computed left to right too (`c^0() t₁ t₂ …`).

**Handlers of an operation.** `E ⊬ op` holds when no frame `handle E′ with
H` of `E` (with the hole in `E′`) has a clause for `op` in `H`:

$$
\square \nVdash op
\qquad
\dfrac{E \nVdash op \qquad op \notin \mathrm{dom}(H)}{\mathsf{handle}\;E\;\mathsf{with}\;H \nVdash op}
\qquad
\dfrac{E \nVdash op}{F[E] \nVdash op}\ (F \text{ any other one-frame context})
$$

A context `E` with `E ⊬ op` may contain handlers of *other* operations:
those let a `perform op` pass (forwarding is the default, §12.4.6).

### 12.3.5 Configurations

A **configuration** of a single thread is `⟨t, σ⟩` with `t` closed and
every location of `t` (and of the values in `σ`) in `dom(σ)`. A configuration
is **terminal** when it is

- `⟨v, σ⟩`: the program **returned** `v`;
- `stop m`: it was **stopped** by an error of its own, saying `m`;
- `exit n`: it **exited** with status `n`.

Configurations are identified up to a renaming of locations.

## 12.4 Reduction

**Judgments.** `⟨t, σ⟩ ⟶ ⟨t′, σ′⟩` is one step of reduction;
`⟨t, σ⟩ ⟶ stop m` and `⟨t, σ⟩ ⟶ exit n` are steps that end the program.
They are defined from a **contraction** relation on redexes, written with
the same arrow and the same store, by the context rules below; a handler's
rules (§12.4.6) contract a redex `handle E[…] with H` that contains its own
context.

### 12.4.0 Context rules

$$
\dfrac{\langle t,\sigma\rangle \longrightarrow \langle t',\sigma'\rangle}
      {\langle E[t],\sigma\rangle \longrightarrow \langle E[t'],\sigma'\rangle}
\;\textsf{(R-Ctx)}
\qquad
\dfrac{\langle t,\sigma\rangle \longrightarrow \mathsf{stop}\;m}
      {\langle E[t],\sigma\rangle \longrightarrow \mathsf{stop}\;m}
\;\textsf{(R-Ctx-Stop)}
\qquad
\dfrac{\langle t,\sigma\rangle \longrightarrow \mathsf{exit}\;n}
      {\langle E[t],\sigma\rangle \longrightarrow \mathsf{exit}\;n}
\;\textsf{(R-Ctx-Exit)}
$$

A stop is **not** an effect: no handler sees it, whatever `E` holds
(§9.11 Note, §14.9.12).

**Decomposition.** Every closed runtime term that is not a value is
`E[r]` for exactly one context `E` and redex `r`, where the redexes are the
left-hand sides of the rules below (with `handle E′[perform op v̄] with H`
counted as one redex when `E′ ⊬ op` and `op ∈ dom(H)`), `perform op v̄`
with no handler of `op` around it in the whole term, `goal name`, `⊥`, and
the **stuck** terms: an application of a value that is not a function (a
literal, a box, a data value, a `cocase`, an array, a location), a `case`
of a value no alternative matches, `unbox` of a value that is not a box,
`.d` of a value that is not a `cocase` with a method for `d`, a primitive
or native given values of the wrong shape. A well-typed program never
reaches a stuck term (Theorem 12.10.2) or `⊥`.

### 12.4.1 Functions, `let`, recursive definitions

$$
\dfrac{}{\langle (\lambda x.\,t)\;v,\ \sigma\rangle \longrightarrow \langle t[v/x],\ \sigma\rangle}\;\textsf{(R-Beta)}
\qquad
\dfrac{\neg\,\mathsf{ev}(v) \qquad v\,\bullet \longrightarrow_{\mathrm{app}} w}{\langle v\;t,\ \sigma\rangle \longrightarrow \langle w,\ \sigma\rangle}\;\textsf{(R-Irr)}
$$

where `v • ⟶_app w` is: `• • ⟶_app •`; `c^k(v̄) • ⟶_app c^{k+1}(v̄)`
(`k < π_c`); `n^k(v̄) • ⟶_app n^{k+1}(v̄)` (`k < π_n`). In R-Irr `t` is
any term, not a value, and is not evaluated (`lib.rs:727–734`, `915`).

$$
\dfrac{}{\langle \mathsf{let}\;x = v\;\mathsf{in}\;t,\ \sigma\rangle \longrightarrow \langle t[v/x],\ \sigma\rangle}\;\textsf{(R-Let)}
\qquad
\dfrac{|\bar v| = \mathit{lvl}_f}{\langle f\langle \bar v\rangle,\ \sigma\rangle \longrightarrow \langle \lfloor M_f\rfloor[\bar v/x_1 \ldots x_{\mathit{lvl}_f}],\ \sigma\rangle}\;\textsf{(R-Rec)}
$$

**R-Rec** unfolds a recursive definition by *re-evaluating its body*, in
the context it was defined in, every time it is referred to (`Env::at_level`,
`lib.rs:629–633`; module documentation, `lib.rs:49–53`). For a function the
body is a `λ`, so this only rebuilds the closure; for a definition that is
not a function it computes the value again at each reference. A program
cannot tell the difference from computing it once except by the steps it
takes (§12.7): a recursive definition that is not a function may have no
effect at all (the checker refuses one, "effects belong to a function
type", and refuses `Div` on one too, [D-7.2]), so what is recomputed is
pure. Non-recursive top-level definitions are `let`s (§12.5.2) and are
computed once; Cut's `val`s are computed once (§14.13.2), which no program
can tell from R-Rec.

### 12.4.2 Data

A constructor value takes its arguments one at a time; the first `π_c`
are dropped unevaluated (R-Irr), the rest are its fields, kept in order.

$$
\dfrac{\pi_c \le k < \pi_c + \varphi_c}{\langle c^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \langle c^{k+1}(\bar v\,v),\ \sigma\rangle}\;\textsf{(R-Con)}
$$

(`lib.rs:862–868`). For a `case`, let the matching alternative of a data
value `c(v̄)` be the one whose head is `c` (by its tag, `lib.rs:740–742`):

$$
\dfrac{(c\;x_1 \ldots x_j \to t) \in \overline{alt} \qquad |\bar v| = \varphi_c \qquad e = j - \varphi_c}
      {\langle \mathsf{case}\;c(\bar v)\;\mathsf{of}\;\{\overline{alt}\},\ \sigma\rangle \longrightarrow \langle t[\bullet/x_1 \ldots x_e,\ \bar v/x_{e+1} \ldots x_j],\ \sigma\rangle}
\;\textsf{(R-Case-Con)}
$$

$$
\dfrac{(b \to t) \in \overline{alt} \qquad b \in \{\mathsf{True}, \mathsf{False}\}}
      {\langle \mathsf{case}\;b\;\mathsf{of}\;\{\overline{alt}\},\ \sigma\rangle \longrightarrow \langle t,\ \sigma\rangle}
\;\textsf{(R-Case-Bool)}
$$

The alternative binds the constructor's implicit arguments first (each
`•`), then its fields, the last innermost (`lib.rs:747–753`). The order of
the alternatives does not matter: at most one has the value's head
(§6.3.10). A literal pattern of any other type has been elaborated to
`Bool` tests (§7.8.6). A `case` with no alternative that matches is stuck
(`lib.rs:755`).

### 12.4.3 Primitives, natives, boxes

$$
\dfrac{}{\langle p()\;v,\ \sigma\rangle \longrightarrow \langle p(v),\ \sigma\rangle}\;\textsf{(R-Prim-Arg)}
\qquad
\dfrac{\delta_p(v_1, v_2) = w}{\langle p(v_1)\;v_2,\ \sigma\rangle \longrightarrow \langle w,\ \sigma\rangle}\;\textsf{(R-Prim)}
\qquad
\dfrac{\delta_p(v_1, v_2) = \mathsf{stop}\;m}{\langle p(v_1)\;v_2,\ \sigma\rangle \longrightarrow \mathsf{stop}\;m}\;\textsf{(R-Prim-Stop)}
$$

`δ_p` is the table of §6.3.4 with the integer arithmetic of §14.9.1
(`Prim::on_ints`, `compiler/idyllic-builtins`; `lib.rs:844–861`): on
`Int`s, `+`, `-`, `*` wrap to 64 bits (two's complement); `/` rounds toward
zero and `%` has the dividend's sign, both wrapping (`−2⁶³ / −1 = −2⁶³`),
and both **stop** when the divisor is `0` ("division by zero"); `<` and
`==` give `True` or `False`; `++` on two strings gives their
concatenation. On values of any other shape `δ_p` is undefined (stuck).

Natives take their erased type parameters (R-Irr), then their arguments and
proofs one at a time; the last one given calls them. Let `N(n) = π_n + α_n
+ ψ_n`.

$$
\dfrac{\pi_n \le k < N(n) - 1}{\langle n^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \langle n^{k+1}(\bar v\,v),\ \sigma\rangle}\;\textsf{(R-Native-Arg)}
$$

$$
\dfrac{k = N(n) - 1 \qquad \delta_n(\bar v\,v,\ \sigma) = (w, \sigma')}{\langle n^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \langle w,\ \sigma'\rangle}\;\textsf{(R-Native)}
\qquad
\dfrac{k = N(n) - 1 \qquad \delta_n(\bar v\,v,\ \sigma) = \mathsf{stop}\;m}{\langle n^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \mathsf{stop}\;m}\;\textsf{(R-Native-Stop)}
$$

`δ_n` is given native by native by §14.10 (named natives, with the
primitives of §14.9 they are) and §14.10.2 (numeric natives, at the width
of their type: sized integers wrap, floats are IEEE 754), as `idyll-eval`
implements them (`native`, `lib.rs:921–1191`). A proof argument (`ψ_n`) is
waited for and not looked at (`lib.rs:886–889`). The natives that read or
write the store, or run code, are given their own rules: cells and thunks
(§12.4.5), and the natives of threads, channels and transactions (§12.9),
which have no rule in the single-threaded fragment (§12.9.1). The type
natives (`Array`, `MArray`, `Ref`, `Thunk`, `Task`, `Channel`, `TVar`,
`Compact`, `FfiArg`, `FfiAnswer`, `EnvVar`, `ProcessOutput`) give `•`
(`lib.rs:969–971`). Calls into C (`Std.Ffi`) are §14.15's and outside the
reference fragment ([D-14.9]).

$$
\dfrac{}{\langle \mathsf{unbox}\;[v],\ \sigma\rangle \longrightarrow \langle v,\ \sigma\rangle}\;\textsf{(R-Unbox)}
$$

`[v]` is a value (`lib.rs:758`); `unbox` of anything else is stuck
(`lib.rs:759–762`).

### 12.4.4 Codata

A `cocase` is a value; a destructor runs the method for it, **on demand**,
every time it observes the value (nothing is kept: a value several readers
look at once each is a `Thunk`, §10).

$$
\dfrac{(d \to t) \in \overline{m}}{\langle (\mathsf{cocase}\;\{\overline{m}\}).d,\ \sigma\rangle \longrightarrow \langle t,\ \sigma\rangle}\;\textsf{(R-Proj)}
$$

$$
\dfrac{k < \pi_d}{\langle d^{k}\;v,\ \sigma\rangle \longrightarrow \langle d^{k+1},\ \sigma\rangle}\;\textsf{(R-Dtor-Param)}
\qquad
\dfrac{}{\langle d^{\pi_d}\;v,\ \sigma\rangle \longrightarrow \langle v.d,\ \sigma\rangle}\;\textsf{(R-Dtor)}
$$

(`observe`, `lib.rs:828–836`; `apply`, `842–843`). A method of a destructor
that takes further arguments is a `λ` (§6.3.12), applied by R-Beta.

### 12.4.5 Cells and thunks

$$
\dfrac{\ell \mathrel{\#} \sigma}{\langle \mathit{newRef}^{k}(\,)\;v,\ \sigma\rangle \longrightarrow \langle \ell,\ \sigma[\ell \mapsto \mathsf{ref}\;v]\rangle}\;\textsf{(R-Ref-New)}
\qquad
\dfrac{\sigma(\ell) = \mathsf{ref}\;v}{\langle \mathit{getRef}^{k}(\,)\;\ell,\ \sigma\rangle \longrightarrow \langle v,\ \sigma\rangle}\;\textsf{(R-Ref-Get)}
$$

$$
\dfrac{\sigma(\ell) = \mathsf{ref}\;w}{\langle \mathit{setRef}^{k}(\ell)\;v,\ \sigma\rangle \longrightarrow \langle (),\ \sigma[\ell \mapsto \mathsf{ref}\;v]\rangle}\;\textsf{(R-Ref-Set)}
$$

(in each, `k = N(n) − 1`; `lib.rs:1039–1050`). A cell is shared: every value
that is `ℓ` sees what is put in it. These are the natives `new`, `get` and
`set` of `Std.Ref` (used as `Ref.new`, `Ref.get`, `Ref.set`), whose runtime
primitives are `newRef`, `getRef` and `setRef` (§14).

A **thunk** is a location whose cell holds the function it was made with
until it is first forced, and from then on what that gave. The caching is
stated with the store, not as an equivalent rule: it is what makes "forced
at most once" true, and the `memo` frame is what `idyll-eval` does
(`Frame::Memo`, `Control::Force`, `lib.rs:396–398, 561–564, 764–767,
900–911, 1036–1037`).

$$
\dfrac{\ell \mathrel{\#} \sigma}{\langle \mathit{delay}^{1}(\,)\;v,\ \sigma\rangle \longrightarrow \langle \ell,\ \sigma[\ell \mapsto \mathsf{put}\;v]\rangle}\;\textsf{(R-Delay)}
\qquad
\dfrac{\ell \mathrel{\#} \sigma}{\langle \mathit{fix}^{1}(\,)\;v,\ \sigma\rangle \longrightarrow \langle \ell,\ \sigma[\ell \mapsto \mathsf{tied}\;v]\rangle}\;\textsf{(R-Fix)}
$$

$$
\dfrac{\sigma(\ell) = \mathsf{kept}\;v}{\langle \mathit{force}^{1}(\,)\;\ell,\ \sigma\rangle \longrightarrow \langle v,\ \sigma\rangle}\;\textsf{(R-Force-Kept)}
\qquad
\dfrac{\sigma(\ell) = \mathsf{put}\;f}{\langle \mathit{force}^{1}(\,)\;\ell,\ \sigma\rangle \longrightarrow \langle \mathsf{memo}\;\ell\;(f\;()),\ \sigma\rangle}\;\textsf{(R-Force-Put)}
$$

$$
\dfrac{\sigma(\ell) = \mathsf{tied}\;f}{\langle \mathit{force}^{1}(\,)\;\ell,\ \sigma\rangle \longrightarrow \langle \mathsf{memo}\;\ell\;(f\;\ell),\ \sigma\rangle}\;\textsf{(R-Force-Tied)}
\qquad
\dfrac{}{\langle \mathsf{memo}\;\ell\;v,\ \sigma\rangle \longrightarrow \langle v,\ \sigma[\ell \mapsto \mathsf{kept}\;v]\rangle}\;\textsf{(R-Memo)}
$$

(`delay`, `force` and `fix` each have `π_n = 1`, `α_n = 1`, so they are
called at `k = 1`.)

**Properties.**

- **Forced at most once.** Between R-Force-Put (or -Tied) on `ℓ` and the
  R-Memo that ends it, `σ(ℓ)` stays `put f` (`tied f`). Once R-Memo has
  run, every `force ℓ` is R-Force-Kept and runs nothing. So in a run in
  which no `force ℓ` happens inside the forcing of `ℓ`, `f` runs at most
  once (conformance `thunk-is-forced-once.idl`, observed through the step
  budget, §12.7.5).
- **Forcing itself.** A `force ℓ` reached while `memo ℓ □` is in the
  context (only possible through `fix`, §10.4) finds `put`/`tied` again
  and starts the forcing again: the run does not end. This is `fix`'s
  `Div` (§10.1).
- **Never forced, never run.** `delay f` does not apply `f`
  (conformance `thunk-never-forced-is-never-run.idl`).
- **Pure functions only.** `delay`'s and `fix`'s functions have no effect
  but `Div` (§10.1), so no output can depend on whether a thunk was
  forced once or twice; the caching is observable only in steps.

**Note.** A `memo ℓ □` frame captured in a `@many` resumption (§12.4.6) is
run again each time the resumption is resumed, writing `kept v` again with
a `v` that, the function being pure, is the same. A conforming
implementation may cache the thunk once.

### 12.4.6 Handlers and operations

An operation takes its erased arguments (evaluated and dropped,
`lib.rs:869–871`), then its arguments; given the last, it is **performed**:

$$
\dfrac{k < \varepsilon_{op}}{\langle op^{k}(\,)\;v,\ \sigma\rangle \longrightarrow \langle op^{k+1}(\,),\ \sigma\rangle}\;\textsf{(R-Op-Erased)}
\qquad
\dfrac{\varepsilon_{op} \le k < \varepsilon_{op} + \alpha_{op} - 1}{\langle op^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \langle op^{k+1}(\bar v\,v),\ \sigma\rangle}\;\textsf{(R-Op-Arg)}
$$

$$
\dfrac{k = \varepsilon_{op} + \alpha_{op} - 1}{\langle op^{k}(\bar v)\;v,\ \sigma\rangle \longrightarrow \langle \mathsf{perform}\;op\;\bar v\,v,\ \sigma\rangle}\;\textsf{(R-Op)}
$$

(`lib.rs:872–879`; `Control::Perform`). `perform op v̄` is not a value and
has no rule of its own: it is the redex of R-Handle-Op when a handler of
`op` is around it, and of R-World (§12.5.1) when none is.

**Deep handlers.** Let `H = {return λx.t_r; …; op [e] λy₁…λy_e.λx₁…λx_α.λk.t_op; …}`.

$$
\dfrac{}{\langle \mathsf{handle}\;v\;\mathsf{with}\;H,\ \sigma\rangle \longrightarrow \langle t_r[v/x],\ \sigma\rangle}\;\textsf{(R-Handle-Return)}
$$

$$
\dfrac{E \nVdash op \qquad op\,[e] \ldots \in H \qquad |\bar v| = \alpha_{op} \qquad \kappa = \mathsf{resume}(\mathsf{handle}\;E\;\mathsf{with}\;H)^{s} \qquad (s, \sigma') = \mathsf{shot}(op, \sigma)}
      {\langle \mathsf{handle}\;E[\mathsf{perform}\;op\;\bar v]\;\mathsf{with}\;H,\ \sigma\rangle \longrightarrow \langle t_{op}[\bullet/\bar y,\ \bar v/\bar x,\ \kappa/k],\ \sigma'\rangle}
\;\textsf{(R-Handle-Op)}
$$

where `shot(op, σ) = (many, σ)` if `op` is `@many`, and `(once ℓ, σ[ℓ ↦
fresh])` with `ℓ # σ` otherwise.

Read: the **nearest** handler with a clause for `op` answers it (`rposition`,
`lib.rs:693–694`): the handlers in `E` are of other operations, and pass
it on. The resumption `κ` is the **captured context from the operation up
to and including its handler** (`kont.split_off(at)`, `lib.rs:705`: the
handler's frame is the first of the frames it keeps), and the clause runs
**in place of the whole `handle`**: outside it, with the handler gone
(`lib.rs:706–720`). So an operation the clause itself performs goes to the
handlers *around* this one (conformance
`handler-clause-runs-outside-its-handler.idl`).

$$
\dfrac{}{\langle \mathsf{resume}(E)^{\mathsf{many}}\;v,\ \sigma\rangle \longrightarrow \langle E[v],\ \sigma\rangle}\;\textsf{(R-Resume-Many)}
\qquad
\dfrac{\sigma(\ell) = \mathsf{fresh}}{\langle \mathsf{resume}(E)^{\mathsf{once}\,\ell}\;v,\ \sigma\rangle \longrightarrow \langle E[v],\ \sigma[\ell \mapsto \mathsf{used}]\rangle}\;\textsf{(R-Resume-Once)}
$$

$$
\dfrac{\sigma(\ell) = \mathsf{used}}{\langle \mathsf{resume}(E)^{\mathsf{once}\,\ell}\;v,\ \sigma\rangle \longrightarrow \mathsf{stop}\;\text{“continuation resumed more than once”}}\;\textsf{(R-Resume-Used)}\ \textbf{[D-12.1]}
$$

Resuming puts the captured context back where the resumption is applied
(`Control::Resume`, `lib.rs:557–560, 914`): the rest of the handled
computation runs **under the same handler** (deep handlers, §9.15), and
what it comes to, through the handler's return clause, is the value of
`κ v`. A clause that never applies `κ` discards the rest of the
computation (an exception); a clause of a `@many` operation may apply it
any number of times, each running the rest from the same point with the
same values (conformance `handler-many-runs-the-rest-twice.idl`).

**R-Resume-Used [D-12.1].** The type system makes a second resumption of
a one-shot operation unreachable (§9.8.3), except through [D-9.2]. Glade
and Silo stop the program there (§9.15); `idyll-eval` keeps no `fresh`/
`used` cell and resumes again, as R-Resume-Many does. Until D-12.1 is
settled a conforming implementation takes one of the two; a program that
reaches the rule is in [D-9.2] already.

**Forwarding.** Forwarding needs no rule: a `perform op v̄` passes every
handler without a clause for `op` (`E ⊬ op`), and an operation that no
handler of the program takes is the world's (§12.5.1). A clause that wants
to answer an operation by performing it again (`op x k → k (op x)`) does
so outside its own handler, so its `op` reaches the next handler out.

**Proposition 12.4.6.1 (one handler answers).** In
`handle E[perform op v̄] with H`, if `E ⊬ op` and `op ∈ dom(H)`, the
decomposition of §12.4.0 makes this `handle` the redex: no handler inside
`E` can answer `op`, and no handler outside is consulted.

### 12.4.7 Goals and `⊥`

$$
\dfrac{}{\langle \mathsf{goal}\;\mathit{name},\ \sigma\rangle \xrightarrow{\ \mathit{writeError}(\text{“reached the goal ?}\mathit{name}\text{\textbackslash n”})\ } \mathsf{exit}\;1}\;\textsf{(R-Goal)}\ \textbf{[D-12.3]}
$$

Reaching a goal (§11, `?name`) writes that it was reached to standard
error and exits with status `1`, as a program that gives up does
(`Control::Goal`, `lib.rs:567–570`). Only an entry in an interactive session
can reach one: a package with a goal does not compile (§11.19.2). The lowering to Cut does not lower
every goal [D-11.7] [D-12.3]. `⊥` has no rule: a program with
`⊥err` is refused (§6.3.14), and an impossible `Forced` case is
unreachable by §7.12.

### 12.4.8 What reduction never does

- It never reduces under a binder, in a method, in an alternative or in a
  clause (§12.3.4).
- It never evaluates an erased term (§12.2.3): `•` is a value, and R-Irr
  drops an argument without evaluating it.
- It never looks at a type: types are `•`.

### 12.4.9 Determinacy

**Proposition 12.4.9.1 (determinacy).** For every configuration `⟨t, σ⟩`
at most one of the rules of §12.4 and §12.5 applies, and its result is
unique up to the choice of fresh locations. So a single-threaded program,
given the same answers by the world, has exactly one run, and one
outcome. Its proof is the unique decomposition of §12.4.0 and the
disjointness of the rules' side conditions on each redex.

## 12.5 The world, programs and outcomes

### 12.5.1 The world

An operation that no handler of the program takes is performed by the
runtime (§9.13). The operations that may reach the world are the
prelude's world operations, `W` (the list `OPERATIONS`,
`compiler/idyllic-world/src/lib.rs:22–76`; their meaning is §14.12, bound
as §14.12.2 says, plus `abort`, below). A **world** is a labelled
transition system over world states,

$$
w \xrightarrow{\;op(\bar a)\,/\,r\;} w'
\qquad r ::= \mathsf{ans}\;b \mid \mathsf{exit}\;n \mid \mathsf{fail}\;m \mid \mathsf{refuse}\;m
$$

saying that, given `op` with the arguments `ā`, the world can answer `b`,
end the program with `exit n`, fail a test with `m`, or refuse the
operation as an error of the program's (`Answer`, `Stop::{Exit, Failed,
Refused}`, `idyllic-world/src/lib.rs:93–109, 158–166`). The world's state
includes what has been written to standard output and standard error, the
input still to be read, the files, the environment, the clock and the
random generator. A world may be nondeterministic (the clock, input,
`Random` seeded from the clock).

Arguments and answers cross by two conversions: `⌜v⌝` gives a value's
argument (an `Int`, a string, an array as a sequence, a byte as an
integer, `Nothing`/`Just` as an option, anything else as `0`:
`world_arg`, `idyll-eval/src/lib.rs:787–799`), and `⌞b⌟` an answer's value
(`()`, an integer, a boolean, a string, a constructor of the prelude's
`Maybe`, `Result`, `List`, `FileMeta`, an array, an array of bytes:
`answer_value`, `lib.rs:802–816`). The program's step is labelled:

$$
\dfrac{E \nVdash op \qquad op \in W \qquad w \xrightarrow{op(\ulcorner\bar v\urcorner)/\mathsf{ans}\,b} w'}
      {\langle E[\mathsf{perform}\;op\;\bar v],\ \sigma\rangle \xrightarrow{\;op(\ulcorner\bar v\urcorner)\,\triangleright\,b\;} \langle E[\llcorner b\lrcorner],\ \sigma\rangle}
\;\textsf{(R-World)}
$$

$$
\dfrac{E \nVdash op \qquad op \in W \qquad w \xrightarrow{op(\ulcorner\bar v\urcorner)/r} w' \qquad r \in \{\mathsf{exit}\;n,\ \mathsf{fail}\;m,\ \mathsf{refuse}\;m\}}
      {\langle E[\mathsf{perform}\;op\;\bar v],\ \sigma\rangle \xrightarrow{\;op(\ulcorner\bar v\urcorner)\,\triangleright\,r\;} \mathsf{end}(r)}
\;\textsf{(R-World-End)}
$$

with `end(exit n) = exit n` and `end(fail m) = end(refuse m) = stop m`
(`perform`, `lib.rs:694–703`). The whole term is `E[perform op v̄]`: there
is no handler of `op` anywhere around it. An operation not in `W` with no
handler is refused by the checker (E-Program, §9.13.2) and stuck here.

The operations of the world, as they end a program:

| Operation | Does | Ending |
| --- | --- | --- |
| `writeOutput s`, `writeError s` | writes `s` to standard output, resp. standard error (after flushing standard output, §14.11.4) | answers `()` |
| `exit n` (`Process`) | | `exit n` (status outside 0..255: [D-14.5]) |
| `fail m` (`Test`) | | `stop m` |
| `abort m` (`Abort`), unhandled | writes `m` and a newline to standard error | `exit 1` (§14.12.2; `idyllic-world/src/lib.rs:513–519`) |
| a refused operation (`secureBytes` of a count out of range, …) | | `stop m` |
| every other operation of §14.12 | as §14.12.1 says | answers |

`Mut` and `Thread` have no operations a handler can take (§9.13.1): cells
are natives (§12.4.5), threads §12.9.

**12.5.1.1 The captured world.** The reference interpreter runs a program
in the **captured world** `w_cap` (`World::captured`,
`idyllic-world/src/lib.rs:197–206`) unless it is run live: its standard
output and standard error are kept, its input is empty (or given lines),
it has no arguments, its random generator (SplitMix64, §14.12.1) starts
from the fixed seed `0x5EED1D71`, and its files, environment and clock are
the real ones. Compile-time runs (§13.1.3) and the conformance programs
use it. It answers no `Net`, terminal or C operation ([D-14.9]).

### 12.5.2 Programs and their entry

A program (§6.7.3) is a signature `Σ` and the term

$$
P \;=\; \mathsf{let}\;x_1 = M_1\;\mathsf{in}\;\ldots\;\mathsf{let}\;x_k = M_k\;\mathsf{in}\;M_0
$$

in context `Γ₀`: its non-recursive top-level definitions as `let`s,
outermost first, and `M₀` its final expression, or `main ()` when it has a
`main` and no expression (`TypeCheckResult::program`, `ran_main`,
`compiler/idyllic-typecheck/src/lib.rs:1999–2008, 2114`). Its recursive
definitions are the constants `f` of `Σ` (`rec_defs`), reached by R-Rec. A
module with neither an expression nor a `main` is not run.

The **initial configuration** of `P` is `⟨⌊P⌋[ρ₀], ∅⟩` (§12.2.2), in the
world's initial state. So each top-level definition is computed once, in
order, before the expression, and each of its effects happens then, once
(conformance `top-level-value-is-computed-once.idl`; §14.13.2 for Cut).

### 12.5.3 Runs

A **run** of `P` in a world is a maximal sequence

$$
\langle\lfloor P\rfloor[\rho_0], \emptyset\rangle, w_0 \;\xrightarrow{\alpha_1}\; C_1, w_1 \;\xrightarrow{\alpha_2}\; C_2, w_2 \;\cdots
$$

in which each step is a step of §12.4 (silent: `w_{i+1} = w_i`) or of
§12.5.1 (labelled `α_{i+1} = op(ā) ▷ r`, with `w_i —op(ā)/r→ w_{i+1}`).
It is **finite**, ending in a terminal configuration (§12.3.5) or a stuck
one, or **infinite**.

### 12.5.4 Outcomes

The **observable outcome** of a run is the triple of §14.1.3: the bytes
the run wrote to standard output (the `writeOutput`s of its labels, in order),
the bytes it wrote to standard error, and its **ending**:

| The run | Ending | Conformance header (§1.5) |
| --- | --- | --- |
| ends in `⟨v, σ⟩` | **returned** `v`; its answer is `v` as the REPL shows it (§14.8.5): where the type of `M₀` has a `Debug` instance and is neither a primitive type nor a type of natural numbers, `M₀` is checked as `debug M₀` and the answer is the string `v`, as it is (`TypeCheckResult::answer_debug`); otherwise `show(v)` (`lib.rs:1223–1325`): a primitive or a natural number as its literal, a list as `#[1, 2]`, a constructor applied to its fields, or nothing for a function, a type, a cell, a thunk or a `cocase` | `value V`, `output` |
| ends in `exit n` | **exited** with status `n` | `exit N` |
| ends in `stop m` | **stopped** by an error of its own (division or remainder by zero, an index out of bounds, `arrayPop` of an empty array, `charFromCode` (`Char.fromCode`) of a non-scalar, `Test.fail`, a refused operation, a second one-shot resumption [D-12.1], the stops of §14.11.2) | `stop` |
| is infinite | **does not end** (divergence) | none: not testable |
| ends stuck | none: a well-typed program never does (Theorem 12.10.2) | |

The meaning of `P` in a world is the set of outcomes of its runs: one
outcome for a single-threaded program in a deterministic world
(Proposition 12.4.9.1), possibly several with threads (§12.9) or a
nondeterministic world. A program that does not end has as output what it
wrote, which may be infinite. `Div` (§9.11) is the effect of possibly
having an infinite run.

## 12.6 Linear values and in-place update

### 12.6.1 The meaning is the copy semantics

Every native that "changes" an array gives a **new** array and leaves the
old one as it was, for whoever still holds it: `arraySet`, `arrayPush`,
`arrayPop`, and the mutable arrays of `Std.Collections.Mut` alike
(`marraySet` is `arraySet`, `marrayGet` gives back the array beside the
element, `marrayFreeze`, `marrayThaw` are the identity: `lib.rs:1063–1137`;
§14.9.9). There is no store cell for an array: an array is a value
`#[v̄]`. This is the meaning of every program that uses arrays, mutable or
not.

### 12.6.2 What a runtime may do instead

**Requirement 12.6.2.1 (reuse is unobservable).** A conforming
implementation **may** reuse the storage of a value `v` in place of making
a new one (update an array where it is, reuse a constructor's cell for
another of the same size) at a step where `v` is **dead**: no part of the
configuration other than the redex being contracted refers to it. It
**must not** let such reuse change the observable outcome of a program:
the outcome must be one the copy semantics gives.

**Theorem 12.6.2.2 (intended).** In a well-typed program, a value of a
linear type (§8.10.1) held at grade `1` that is consumed by a native that
gives back a value of the same type (`write`, `St`'s state) is dead at that
step. So a runtime that updates such a value in place, by its type alone
(Glade's and Silo's mutable arrays: `stSetArray`, §14.9.9) or by a
reference count of one (§16.4), meets Requirement 12.6.2.1.

The theorem rests on §8.10.3's guarantee (at most one live reference to a
value of a linear type). It fails where that guarantee fails: a linear
value captured by a closure or a partial application that is called more
than once ([D-8.3]), and a one-shot resumption captured by a closure
([D-9.2]). Glade then updates a value that is not dead, and its outcome is
not the copy semantics' **[D-12.2]** (conformance
`linear-write-is-not-observed.idl`: the copy semantics gives
`(#[1; 0], #[0; 2])`, Glade `(#[1; 0], #[1; 2])`).

## 12.7 The reference machine and steps

### 12.7.1 Why a second relation

Step budgets are observable: a macro that needs one more step than its
budget is an error (§13.7.5), so every implementation must count steps the
same way, to the step. Steps of `⟶` cannot be that unit: `⟶` substitutes,
and its steps leave out work every implementation does (finding a
variable's value, returning a value to what waits for it, taking a term
apart to find the redex), and count a substitution of any size as one.
So this specification counts **transitions of the reference machine**, the
CEK machine of `idyll-eval` (`idyll-eval/src/lib.rs`), which
`IdyllBoot/src/Machine.idl` ports transition for transition and which
`compiler/idyllic/tests/boot.rs` (`boot_evaluates_as_idyll_eval`,
`2286–2330`) holds to the same counts, including the step at which a run
runs out. The machine's transitions are given here as a second relation,
normative **for step counts only** (§12.1.2); Theorem 12.8.1 says it
computes what `⟶` does.

### 12.7.2 States

```
S ::= 'ev' '(' M ',' ρ ',' K ')'      (* evaluate the Core term M in ρ *)
    | 'rt' '(' V ',' K ')'            (* return the machine value V *)
    | 'pf' '(' op ',' V* ',' K ')'    (* op performed with these arguments *)
    | 'rs' '(' F* ',' V ',' K ')'     (* a resumption's frames, given V *)
    | 'fc' '(' ℓ ',' V ',' V ',' K ')'  (* a thunk forced the first time: its function, its argument *)
    | 'gl' '(' NAME ')'               (* a goal reached *)
K ::= F*                               (* the continuation, innermost first *)
F ::= 'arg' '(' M ',' ρ ')' | 'call' '(' V ')' | 'case' '(' alts ',' ρ ')'
    | 'let' '(' M ',' ρ ')' | 'box' | 'unbox' | 'proj' '(' d ')'
    | 'handle' '(' R ',' H ',' ρ ')' | 'memo' '(' ℓ ')'
ρ ::= V*                                (* an environment, innermost first: a de Bruijn index counts along it *)
```

`M` is a Core term, not erased (the machine erases as it goes, §12.2.4);
`V` ranges over `idyll-eval`'s `Value` (`lib.rs:85–136`): closures
`⟨λ.M, ρ⟩` and objects `⟨cocase, ρ⟩` in place of §12.3.1's closed terms.
The frames are `Frame` (`lib.rs:377–399`), the controls `Control`
(`lib.rs:402–414`). `ρ|_j` is the environment's outermost `j` values
(`Env::at_level`).

### 12.7.3 Transitions

One **step** is one transition `S ↦ S′` below. Each is one iteration of
the loop of `Program::run` (`lib.rs:537–572`): an `eval` (`577–682`), a
`ret` (`723–769`, with the `apply` it calls, `838–918`, in the same step),
a `perform` (`692–721`), a resume, a force or a goal.

| Name | From | To | `lib.rs` |
| --- | --- | --- | --- |
| M-Erase | `ev(T, ρ, K)`, `T` a type, grade or row form | `rt(•, K)` | 581–590 |
| M-Handle | `ev(handle M with R; H, ρ, K)` | `ev(M, ρ, handle(R, H, ρ)·K)` | 591–594 |
| M-Lit | `ev(ℓit, ρ, K)` | `rt(ℓit, K)` | 595–604 |
| M-Prim | `ev(p, ρ, K)` | `rt(p(), K)` | 605 |
| M-Var | `ev(xᵢ, ρ, K)` | `rt(ρ(i), K)` | 606–609 |
| M-Const | `ev(κ, ρ, K)`, `κ` a type, constructor, operation, native or destructor | `rt(•` / `c^0()` / `op^0()` / `n^0()` / `d^0, K)` | 611–627 |
| M-Rec | `ev(f, ρ, K)` | `ev(M_f, ρ|_{lvl_f}, K)` | 629–633 |
| M-Meta | `ev(?m, ρ, K)` | `ev(sol(m), ρ, K)` | 635–638 |
| M-Erased | `ev(⟨Erased⟩M, ρ, K)` | `rt(•, K)` | 640 |
| M-Goal | `ev(⟨Goal n⟩M, ρ, K)` | `gl(n)` | 641 |
| M-Forced | `ev(⟨Forced⟩case M of {h x̄ → N; …}, ρ, K)` | `ev(N, •^{|x̄|}·ρ, K)` | 643–652 |
| M-Note | `ev(⟨n⟩M, ρ, K)`, `n` = `Binds`, `Has`, `At` (or `Forced` on a non-`case`) | `ev(M, ρ, K)` | 651, 653 |
| M-Lam | `ev(λ.M, ρ, K)` | `rt(⟨λ.M, ρ⟩, K)` | 654 |
| M-App | `ev(M N, ρ, K)` | `ev(M, ρ, arg(N, ρ)·K)` | 655–658 |
| M-Case | `ev(case M of alts, ρ, K)` | `ev(M, ρ, case(alts, ρ)·K)` | 659–662 |
| M-Let | `ev(let M in N, ρ, K)` | `ev(M, ρ, let(N, ρ)·K)` | 663–666 |
| M-Box | `ev([M], ρ, K)` | `ev(M, ρ, box·K)` | 667–670 |
| M-Unbox | `ev(unbox M, ρ, K)` | `ev(M, ρ, unbox·K)` | 671–674 |
| M-Cocase | `ev(cocase ms, ρ, K)` | `rt(⟨cocase ms, ρ⟩, K)` | 675 |
| M-Proj | `ev(M.d, ρ, K)` | `ev(M, ρ, proj(d)·K)` | 676–679 |
| M-Done | `rt(V, ε)` | the run returns `V` | 549–553 |
| M-Ret-Handle | `rt(V, handle(R, H, ρ)·K)` | `ev(body(R), V·ρ, K)` | 726 |
| M-Ret-Arg | `rt(V, arg(N, ρ)·K)`, `ev(V)` | `ev(N, ρ, call(V)·K)` | 728–730 |
| M-Ret-Irr | `rt(V, arg(N, ρ)·K)`, `¬ev(V)` | `apply(V, •, K)` | 731–733 |
| M-Ret-Call | `rt(V, call(F)·K)` | `apply(F, V, K)` | 735 |
| M-Ret-Case | `rt(V, case(alts, ρ)·K)` | `ev(N, v̄·•^e·ρ, K)` for the matching alternative | 736–756 |
| M-Ret-Let | `rt(V, let(N, ρ)·K)` | `ev(N, V·ρ, K)` | 757 |
| M-Ret-Box | `rt(V, box·K)` | `rt([V], K)` | 758 |
| M-Ret-Unbox | `rt([V], unbox·K)` | `rt(V, K)` | 759–762 |
| M-Ret-Proj | `rt(⟨cocase ms, ρ⟩, proj(d)·K)` | `ev(m_d, ρ, K)` | 763, 828–836 |
| M-Ret-Memo | `rt(V, memo(ℓ)·K)` | `rt(V, K)`, `σ(ℓ) := kept V` | 764–767 |
| M-Perform | `pf(op, V̄, F₁⋯F_j·handle(R, H, ρ)·K)`, no `Fᵢ` a handler of `op` | `ev(body(H(op)), κ·V̄·•^e·ρ, K)`, `κ = F₁⋯F_j·handle(R, H, ρ)` | 692–694, 705–720 |
| M-World | `pf(op, V̄, K)`, no handler of `op` in `K` | `rt(⌞b⌟, K)`, or the run ends (R-World-End) | 694–703 |
| M-Resume | `rs(F̄, V, K)` | `rt(V, F̄·K)` | 557–560 |
| M-Force | `fc(ℓ, F, A, K)` | `apply(F, A, memo(ℓ)·K)` | 561–564 |
| M-Goal-End | `gl(n)` | writes the goal to standard error; the run exits with `1` | 567–570 |

where `apply(F, A, K)` (`lib.rs:838–918`), done within the step that
calls it, is: for a closure `⟨λ.M, ρ⟩`, `ev(M, A·ρ, K)`; for a resumption
`F̄`, `rs(F̄, A, K)`; for `•`, `rt(•, K)`; for a partial constructor,
primitive, operation, native or destructor, the R-rule of §12.4 that
applies, giving `rt(V′, K)` (one more argument taken, or the primitive's
or native's result), `pf(op, V̄, K)` (R-Op), `ev(m_d, ρ, K)` (R-Dtor),
`fc(ℓ, f, a, K)` (R-Force-Put, R-Force-Tied: the function and `()` or the
thunk), `rt(v, K)` (R-Force-Kept), or the end of the run (R-Prim-Stop,
R-Native-Stop). A clause body and a return clause are entered under their
lambdas without a step (`under_lambda`, `lib.rs:1194–1200`).

### 12.7.4 Counting

The **steps of a run** are its transitions, counted from the initial state
`ev(P, ρ₀, ε)` with count `0`, the transition that ends the run included
(M-Done, the step that stops, exits or meets the goal). So the program `42`
takes two steps: M-Lit, then M-Done.

A run **given a budget of `N` steps** (fuel, `lib.rs:536–546`) takes
transitions while its count is below `N`; if it has not ended after `N`
transitions it **runs out** (`OutOfFuel`) there. A run of exactly `N`
transitions ends normally within a budget of `N`. A watched run (§13.1.3)
is also asked, before the transition that would make the count a multiple
of `65 536` (`WATCHED_EVERY`, `lib.rs:492, 541–545`), whether to go on.

**Budgets of this specification counted in these steps:** a macro run,
`2·10⁸`; a derive run, `2·10⁹` (§13.7.5); the conformance programs'
reference runs, `5·10⁶` (§1.5).

### 12.7.5 Steps as a test of evaluation

A program's outcome never depends on its step count. But a conformance
program run with the reference budget can observe *that* some work is not
done: an erased argument, a thunk forced a second time, a codata method
not observed, a top-level value referred to again. Each of the conformance
programs `erased-argument-is-never-run.idl`,
`erased-box-contents-are-never-run.idl`, `thunk-is-forced-once.idl`,
`thunk-never-forced-is-never-run.idl`,
`codata-method-not-observed-is-never-run.idl` and
`top-level-value-is-computed-once.idl` returns within `5·10⁶` steps only
because a computation of a few million steps is skipped or done once. (On
Glade, which has a time limit instead, they test nothing more than their
answer.)

## 12.8 The machine implements reduction

### 12.8.1 Decoding a machine state

A machine state is read as a configuration by substituting environments
into terms and frames into contexts:

- a machine value `V` is decoded to a runtime value `V°`: a closure
  `⟨λ.M, ρ⟩` to `λx. ⌊M⌋[ρ°]`, an object `⟨cocase ms, ρ⟩` to
  `cocase ⌊ms⌋[ρ°]`, a resumption of frames `F̄` to `resume(F̄°)^s`, every
  other value to itself (`Value::Ref` and `Value::Thunk` to locations, the
  shared cells forming `σ`);
- a frame to a one-hole context: `arg(N, ρ)° = □ ⌊N⌋[ρ°]`; `call(V)° =
  V° □`; `case(alts, ρ)° = case □ of ⌊alts⌋[ρ°]`; `let(N, ρ)° = let x = □
  in ⌊N⌋[ρ°]`; `box° = [□]`; `unbox° = unbox □`; `proj(d)° = □.d`;
  `handle(R, H, ρ)° = handle □ with ⌊H⌋[ρ°]`; `memo(ℓ)° = memo ℓ □`; and
  `K° = F₁°[F₂°[⋯]]`, innermost first;
- `ev(M, ρ, K)° = K°[⌊M⌋[ρ°]]`, `rt(V, K)° = K°[V°]`,
  `pf(op, V̄, K)° = K°[perform op V̄°]`, `rs(F̄, V, K)° = K°[resume(F̄°) V°]`,
  `fc(ℓ, F, A, K)° = K°[memo ℓ (F° A°)]` (the force already taken), and
  `gl(n)° = goal n`.

### 12.8.2 The correspondence theorem

**Theorem 12.8.1 (the reference machine implements `⟶`).** Let `P` be a
well-typed single-threaded program whose recursive definitions and
metavariables are those of its signature. Then, writing `S₀ =
ev(P, ρ₀, ε)`:

1. *(soundness)* if `S ↦ S′` then `S° ⟶^{≤1} S′°` (with the same label
   for M-World), and for each `S` the transitions that decode to no
   `⟶` step (the **administrative** ones: M-Var, M-Lit, M-Prim, M-Const,
   M-Lam, M-Cocase, M-Erase, M-Erased, M-Meta, M-Note, M-Forced, M-App,
   M-Case, M-Let, M-Box, M-Unbox, M-Proj, M-Handle, M-Ret-Arg) form no
   infinite sequence;
2. *(completeness)* if `S° ⟶ C` then `S ↦⁺ S′` with `S′° = C`;
3. *(outcomes)* the run of the machine from `S₀` in a world and the run
   of `⟶` from `⟨⌊P⌋[ρ₀], ∅⟩` in the same world have the same labels,
   the same output and the same ending, the answer `V` decoding to the
   value `v` (and `show(V)` being the REPL's text of `v`), and one is
   infinite exactly when the other is.

*Sketch.* By cases on the transition, comparing with §12.4: M-Ret-Call on
a closure is R-Beta (the environment extension `A·ρ` decodes to the
substitution `[A°/x]`); M-Ret-Let is R-Let; M-Rec is R-Rec (`ρ|_{lvl_f}`
decodes to `x₁ … x_{lvl_f} := v̄`, which is why erasure writes
`f⟨x₁ … x_{lvl_f}⟩`); M-Ret-Case is R-Case-Con or R-Case-Bool; M-Ret-Irr is
R-Irr; M-Ret-Proj is R-Proj; M-Ret-Unbox is R-Unbox; M-Ret-Memo is R-Memo;
M-Force followed by the `apply` is R-Force-Put/-Tied; M-Ret-Handle is
R-Handle-Return; the pair `apply` giving `pf(op, V̄, K)` then M-Perform is
R-Op followed by R-Handle-Op, the frames `F₁ ⋯ F_j·handle(R, H, ρ)` being
exactly the context `handle E with H` of the rule (the search
`rposition` is the condition `E ⊬ op`), and the clause entered with the
continuation below the handler being the clause "in place of the whole
`handle`"; M-Resume after a resumption's `apply` is R-Resume-Many. The
administrative transitions only take a term apart or hand a value to its
frame, which leaves the decoded configuration unchanged (`ev(M N, ρ, K)°
= K°[⌊M⌋[ρ°] ⌊N⌋[ρ°]] = ev(M, ρ, arg(N, ρ)·K)°`); each strictly decreases
the size of the control term or moves a value one frame toward a
non-administrative transition, so they terminate. Completeness follows
from the unique decomposition (§12.4.0): the machine's administrative
transitions find exactly the redex `E[r]` of `S°`, and the next
non-administrative one contracts it. ∎

**The one difference.** `idyll-eval` resumes a one-shot resumption a
second time (as R-Resume-Many) where R-Resume-Used stops [D-12.1]: for
programs that never reach R-Resume-Used, which the type system intends
to be all of them, the theorem holds as stated.

**Status.** Theorem 12.8.1 is the correspondence the reference
interpreter was written to (its module documentation, `lib.rs:1–65`, is
this chapter in brief); it is held to by testing, not by proof: every
conformance program, `idyll-eval/tests/*.rs`, and the agreement tests of
§12.8.3.

### 12.8.3 What Glade and Silo must agree with

**Requirement 12.8.3.1.** Requirement 14.16.1.1 holds with "the
specification of chapter 12" being this chapter: for every well-typed
program `P` and every runtime (Glade, any engine; Silo, any optimisation
level or profile), running the Cut `P` lowers to must give one of the
observable outcomes §12.5.4 gives `P`, compared as §14.16.2 says. The
lowering to Cut (§14.8) must preserve the meaning of §12: the order of
§12.3.4 (Requirement 14.8.4.1), erasure (§12.2.3, Requirement 14.8.3.1),
the handlers of §12.4.6 (§14.7.2), the endings of §12.5.4 (§14.11).

This settles, for the specification, the question of [D-14.3]: this
chapter, and the reference machine as its implementation, define what a
program means; Cut's own interpreter answers to it through the lowering.
(Glade's `docs/CUT.md` still says otherwise.)

Agreement is tested by `idyll-eval/tests/spec.rs` (every corpus program
and tutorial session on the reference machine and on Glade; programs that
stop or exit on Glade and Silo; and that the reference machine never gets
stuck), `idyll-eval/tests/machines.rs` (Cut's interpreter and the AxCut
machine), the Cut corpus on both runtimes (§14.16.1), and the conformance
programs (§1.5), which run on the reference machine and on Glade.

## 12.9 Threads, channels and transactions

### 12.9.1 The single-threaded fragment

The rules of §12.4–§12.5 are the **single-threaded fragment**: they have
no rule for a native of `Std.Thread` or `Std.Stm`. The reference machine
covers exactly this fragment: it stops a program that calls one with
"threads run only on Glade and Silo" (`lib.rs:972–993`), which is not an
outcome of the program but a limit of the machine, and the conformance
runner then runs the program on Glade alone ([D-14.9]). This section is
the specification of threads; Glade and Silo implement it (§14.14 states
the same requirements in Cut's terms).

### 12.9.2 Configurations of threads and interleaving

A **configuration of threads** is

$$
\mathcal{C} = \langle \Theta;\ \mathit{Ch};\ \mathit{TV};\ \mathit{Tk} \rangle
$$

- `Θ` maps thread names `θ` to threads `⟨t, σ, L, c, rel⟩`: a term, the
  thread's **own** store (cells and thunks are never shared, §12.9.3), its
  transaction log `L` (or none), whether it has been asked to cancel
  (`c`), and its stack of releases (`threadDefer`, §14.14.1). `θ₀` is the
  first thread, running the program.
- `Ch` maps channels to queues of values (first in, first out).
- `TV` maps `TVar`s to a value and the **version** at which it was last
  committed; `TV` also holds the global version counter.
- `Tk` maps each thread to its **task state**: `running`, `done v` or
  `failed m`.

The step relation `𝒞 ⟹ 𝒞′` (and `⟹` labelled by a world operation) lets
**any one thread that can step take one step**: the choice is free, so a
program may have more than one run and more than one outcome.

$$
\dfrac{\Theta(\theta) = \langle t, \sigma, L, c, \mathit{rel}\rangle \qquad \langle t,\sigma\rangle \xrightarrow{\alpha} \langle t',\sigma'\rangle \qquad \neg(c \wedge \alpha \text{ is a world label})}
      {\langle \Theta; \ldots\rangle \Longrightarrow_{\alpha} \langle \Theta[\theta \mapsto \langle t', \sigma', L, c, \mathit{rel}\rangle]; \ldots\rangle}
\;\textsf{(R-Th-Step)}
$$

with `α` silent or a world label (§12.5.1); the world is shared by all
threads and answers their operations in the order they are taken. The
natives below are rules on `𝒞` whose redex is in thread `θ`, `E[n^k(v̄)
v]` with `k = N(n) − 1`, written `θ : E[n v̄]`.

**Scheduling is unspecified** (§14.14.1): a runtime may run threads on
many cores, preempt them, or run one until it waits. Every outcome a
sequence of `⟹` steps allows is conforming, and an implementation need not
be able to produce every one of them. A thread waits (has no step) only in
`threadAwait`, `channelReceive`, `stmWait` and `Time.sleep`; a runtime
**should** not leave a thread that can step without a step for ever while
it waits for nothing else (fairness is not otherwise specified).

### 12.9.3 Threads

**Copies.** What crosses to another thread — the function a thread is
started with and everything it reaches, a message, a thread's answer, a
value put in a `TVar` — is a **copy**, `copy(v)`: the same value, with the
sharing inside it kept. A value that reaches a cell (a location of the
sending thread's store), a mutable array (which a runtime holds in place,
§12.6) or a resumption has no copy: trying to send one stops the sending
thread (`stop "thread: cannot pass a Ref to another thread"`, §14.14.1). No
message to another thread may hold a thunk (§10.5). Tasks,
channels, `TVar`s and compact regions are handles, copied as themselves.
By §8.10.4 no value of a linear type is ever sent.

$$
\dfrac{\theta' \text{ fresh} \qquad \mathsf{copy}(f) = f'}
      {\theta : E[\mathit{threadSpawn}\;f] \;\Longrightarrow\; \theta : E[\theta'],\ \ \Theta[\theta' \mapsto \langle f'\;(),\ \emptyset,\ \cdot,\ \mathsf{false},\ \cdot\rangle],\ \mathit{Tk}[\theta' \mapsto \mathsf{running}]}
\;\textsf{(R-Th-Spawn)}
$$

The new thread starts with **no handlers** (its term has no `handle`
around it) and an empty store: what it may perform is the world's
operations and `abort` (§9.14).

$$
\dfrac{\mathit{Tk}(\theta') = \mathsf{done}\;v}
      {\theta : E[\mathit{threadAwait}\;\theta'] \;\Longrightarrow\; \theta : E[\mathsf{copy}(v)]}
\;\textsf{(R-Th-Await)}
\qquad
\dfrac{\mathit{Tk}(\theta') = \mathsf{failed}\;m}
      {\theta : E[\mathit{threadAwait}\;\theta'] \;\Longrightarrow\; \theta \text{ fails with } m}
\;\textsf{(R-Th-Await-Fail)}
$$

$$
\dfrac{\Theta(\theta) = \langle v, \ldots, \mathit{rel}\rangle \qquad \theta \ne \theta_0}
      {\mathcal{C} \Longrightarrow \text{run } \mathit{rel} \text{ newest first, then } \mathit{Tk}[\theta \mapsto \mathsf{done}\;v]}
\;\textsf{(R-Th-Done)}
$$

**Failing and ending.** A thread `θ ≠ θ₀` whose step would be `stop m`
(any stop of §12.5.4, its own `threadFail m`, or an `abort` that
`Std.Thread.spawn`'s wrapper turns into one) **fails**, and the program goes
on; a stop in `θ₀`, an `exit` in any thread, or `θ₀` returning ends the
program, and the other threads are abandoned:

$$
\dfrac{\theta \ne \theta_0 \qquad \langle t,\sigma\rangle \longrightarrow \mathsf{stop}\;m}
      {\mathcal{C} \Longrightarrow \text{run } \theta\text{'s releases newest first, then } \mathit{Tk}[\theta \mapsto \mathsf{failed}\;m]}
\;\textsf{(R-Th-Fail)}
$$

$$
\dfrac{\Theta(\theta_0) = \langle v, \ldots\rangle \ \text{or}\ \langle t_0,\sigma_0\rangle \longrightarrow \mathsf{stop}\;m \ \text{or}\ \exists\theta.\ \langle t_\theta,\sigma_\theta\rangle \longrightarrow \mathsf{exit}\;n}
      {\mathcal{C} \Longrightarrow \text{run } \theta_0\text{'s releases, then end: returned } v \text{, resp. } \mathsf{stop}\;m \text{, } \mathsf{exit}\;n}
\;\textsf{(R-Th-End)}
$$

**Yield, cancel.** `threadYield ()` is `()` (a hint to the scheduler).
`threadCancel θ′` sets `θ′`'s `c` (none if `θ′` is done; twice is once).
A thread whose `c` is set **fails with `cancelled`** at its next step that
is a world label or a thread native (instead of taking it), at once if it
is waiting in one, or, if it takes none, at a preemption point after some
grace the runtime chooses (§14.14.1). `threadCancelled ()` answers `c` and,
once it has answered `true`, the thread is no longer failed at a
preemption point. `threadDefer g`, `threadTake key ran`: §14.14.1.

**Deadlock.** When no thread can step and none waits in `Time.sleep` or
in an operation of the world, the program is stopped (§14.11.2):

$$
\dfrac{\forall \theta.\ \theta \text{ waits in } \mathit{threadAwait},\ \mathit{channelReceive} \text{ or } \mathit{stmWait}}
      {\mathcal{C} \Longrightarrow \mathsf{stop}\;\text{“deadlock: every thread is waiting …”}}
\;\textsf{(R-Th-Deadlock)}
$$

### 12.9.4 Channels

$$
\dfrac{ch \text{ fresh}}{\theta : E[\mathit{channelNew}\;()] \Longrightarrow \theta : E[ch],\ \mathit{Ch}[ch \mapsto \varepsilon]}\;\textsf{(R-Ch-New)}
\qquad
\dfrac{\mathit{Ch}(ch) = \bar w}{\theta : E[\mathit{channelSend}\;ch\;v] \Longrightarrow \theta : E[()],\ \mathit{Ch}[ch \mapsto \bar w\,\mathsf{copy}(v)]}\;\textsf{(R-Ch-Send)}
$$

$$
\dfrac{\mathit{Ch}(ch) = w\,\bar w}{\theta : E[\mathit{channelReceive}\;ch] \Longrightarrow \theta : E[w],\ \mathit{Ch}[ch \mapsto \bar w]}\;\textsf{(R-Ch-Receive)}
$$

A channel is unbounded: sending never waits. Receiving from an empty
channel waits.

### 12.9.5 Transactions

`Std.Stm`'s `atomically`, `retry`, `orElse`, `read`, `write` are
Idyll code (`lib/Std/src/Stm.idl`): a transaction is a function of effect
`Stm` alone, run by `atomically` under a handler of `Stm`'s operations
`retrySignal`, `conflictSignal`, which are never resumed. The runtime
provides the log and the commit, as these rules (§14.14.3):

$$
\dfrac{}{\theta : E[\mathit{stmBegin}\;()] \Longrightarrow \theta : E[()],\ L_\theta := \langle \mathit{start} = \text{the version now},\ \mathit{reads} = \emptyset,\ \mathit{writes} = \emptyset\rangle}\;\textsf{(R-Stm-Begin)}
$$

$$
\dfrac{\mathit{TV}(tv) = (v, \nu) \qquad \nu \le L.\mathit{start}}{\theta : E[\mathit{stmRead}\;tv] \Longrightarrow \theta : E[\mathsf{Just}\;(L.\mathit{writes}(tv) \text{ if any, else } v)],\ L.\mathit{reads} \mathrel{+}= tv}\;\textsf{(R-Stm-Read)}
$$

$$
\dfrac{\mathit{TV}(tv) = (v, \nu) \qquad \nu > L.\mathit{start}}{\theta : E[\mathit{stmRead}\;tv] \Longrightarrow \theta : E[\mathsf{Nothing}]}\;\textsf{(R-Stm-Conflict)}
\qquad
\dfrac{}{\theta : E[\mathit{stmWrite}\;tv\;v] \Longrightarrow \theta : E[()],\ L.\mathit{writes}[tv \mapsto \mathsf{copy}(v)]}\;\textsf{(R-Stm-Write)}
$$

$$
\dfrac{\forall tv \in L.\mathit{reads}.\ \mathit{TV}(tv).\nu \le L.\mathit{start} \qquad \nu' = \text{the version now} + 1}
      {\theta : E[\mathit{stmCommit}\;()] \Longrightarrow \theta : E[\mathsf{True}],\ \mathit{TV}[tv \mapsto (L.\mathit{writes}(tv), \nu')]_{tv \in \mathrm{dom}(L.\mathit{writes})}}
\;\textsf{(R-Stm-Commit)}
$$

$$
\dfrac{\exists tv \in L.\mathit{reads}.\ \mathit{TV}(tv).\nu > L.\mathit{start}}{\theta : E[\mathit{stmCommit}\;()] \Longrightarrow \theta : E[\mathsf{False}]}\;\textsf{(R-Stm-Fail)}
$$

$$
\dfrac{\exists tv \in L.\mathit{reads}.\ \mathit{TV}(tv).\nu > L.\mathit{start}}{\theta : E[\mathit{stmWait}\;()] \Longrightarrow \theta : E[()]}\;\textsf{(R-Stm-Wait)}
$$

so `stmWait ()` waits until some `tv` the log read has been committed
since the transaction began; `stmNew v` makes a `TVar` holding `copy(v)` at the
current version; `stmNest`, `stmMerge`, `stmRollback` push a nested log,
merge it into its parent, or drop its writes keeping its reads (for
`orElse`). R-Stm-Commit is **one step**: no other thread's step comes
between its check and its writes. That is atomicity.

**Requirement 12.9.5.1 (serializability).** This is Requirement
14.14.3.1: every outcome is one that some order of the committed
transactions, each run alone, gives; and a transaction never computes with
a view of the `TVar`s that no such order shows it (a read that would is a
conflict, R-Stm-Conflict, and the attempt is abandoned and run again).
Conformance `transactions-are-atomic.idl` has one outcome for every
interleaving.

**`retry`.** A transaction that performs `retrySignal` (by `retry` or
`check`) is abandoned; `atomically` then performs `stmWait` and runs it
again: the thread waits until something the transaction read changes.

## 12.10 Soundness

The statements below are **theorems the implementations are held to by
testing**: no proof exists. They refine Conjectures 7.15.1 and 7.15.4 now
that `⟶` is defined. A counterexample is a bug, in the checker or in an
implementation, unless it is one of the known holes of §12.10.4.

### 12.10.1 Subject reduction

**Theorem 12.10.1 (subject reduction).** Let `⊢ Σ` and `· ⊢ M : A ! ε`.
If `⟨⌊M⌋, ∅⟩ ⟶* ⟨t, σ⟩`, then there are a store typing `Ψ` (a type for
each location: `Ref B`, `Thunk B`, or a one-shot resumption's) with
`Ψ ⊢ σ`, and a Core term `M′` well typed in `Ψ`, `· ; Ψ ⊢ M′ : A ! ε′`
with `ε′ ⊆ ε`, such that `⌊M′⌋ = t` up to the forms only reduction makes
(each `memo`, `perform` and `resume` read back as the Core it came from).
The same holds through world steps, the world's answer having the
operation's result type (§9.13.1).

### 12.10.2 Progress

**Theorem 12.10.2 (progress).** Let `⊢ Σ` and let `P` be a program with
`· ⊢ P : A ! ε`, `ε ⊆ Eff` (E-Program, §9.13.2). Every configuration
`⟨t, σ⟩` reachable from `P`'s initial configuration (through steps of
§12.4 and §12.5) is one of:

1. a value `⟨v, σ⟩` — and if `A` is a data type `D P̄ Ī`, `v` is a
   saturated constructor of `D` applied to values (canonical forms);
2. able to take a step `⟨t, σ⟩ ⟶ ⟨t′, σ′⟩`;
3. `E[perform op v̄]` with `E ⊬ op` and `op ∈ W` (a step the world
   answers, §12.5.1);
4. able to end the program with an error of its own: a step to
   `stop m` (§12.5.4), to `exit n`, or `goal name` (R-Goal).

In particular a well-typed program is never **stuck** (§12.4.0), never
applies `•` where a value is wanted, never reaches `⊥`, and never performs
an operation no handler and no world takes. In the threaded semantics
(§12.9) the same holds of each thread, plus a thread may **wait**, and a
configuration in which every thread waits is a deadlock (§12.9.3).

### 12.10.3 Erasure is sound

**Theorem 12.10.3 (erased terms are never needed).** In a run of a
well-typed program, no rule ever needs to look at a `•` that erasure or
R-Irr put in place of a term: `•` is only applied (R-Irr), bound and not
used, or given to a native as an erased parameter. Equivalently, replacing
every erased term by any other closed term of its type does not change the
outcome. This is §8.8's "a position of grade 0 is never computed", which
rests on §8's usage check and §7.12 (types are total).

### 12.10.4 Where these fail: the known holes

Each accepted program below breaks a theorem above. Each is a divergence.

| Divergence | Theorem broken | What happens at run time |
| --- | --- | --- |
| [D-7.3] `@terminating` is an unchecked promise | 12.10.2, 12.10.3 | a vouched definition that does not terminate gives a "proof" of `Void` from pure code, eliminated at grade `0`; the program is **stuck**: Glade stops with "invoked a Data", an `Int` applied as a function (`07-types/terminating-vouched-unsound.idl`) |
| [D-8.3] a linear value captured by a closure or partial application | 12.6.2.2 (and so agreement, 12.8.3.1) | the copy semantics and an in-place runtime give different answers: [D-12.2] |
| [D-8.6] implicit arguments solved by unification are not charged | 12.10.3, 12.10.2 | an erased variable reaches run time as `•`; the program is **stuck** where a number is wanted (Glade: "expected a number, got ()", `08-grades/implicit-argument-solved-is-charged.idl`) |
| [D-9.1] a handled computation and its return clause are counted once | §8's exact and relevant grades (not progress) | a clause that does not resume drops the rest of the computation, so a variable of grade `1` used there is used `0` times; no stuck state, no duplication |
| [D-9.2] a one-shot resumption captured by a closure | 12.10.2 as intended, 12.6.2.2 | R-Resume-Used is reached: Glade and Silo stop, `idyll-eval` resumes again [D-12.1]; a linear value in the rest of the computation may then be used twice |

**Note.** Pure division and remainder by zero and `arraySet` out of bounds
stop the program [D-7.4]: case 4 of Theorem 12.10.2 allows it, so they are
not holes in progress, but Conjecture 7.15.2's canonicity of the pure
fragment holds only up to them.

## Sources

- `idyll-eval/src/lib.rs`: the CEK machine. Module documentation (1–65),
  `Value` (85–136), `Thunk` (140–148), `Frame` (377–399), `Control`
  (402–414), `EvalError` (418–430), `evaluate`, `evaluate_in`,
  `evaluate_watched`, `WATCHED_EVERY` (477–515), `initial_env` (519–523),
  `Program::run` (526–573: fuel, watch, the step count, resume, force,
  goal), `eval` (577–682), `perform` (692–721), `ret` (723–769),
  `evaluates_argument` (775–782), `world_arg` (787–799), `answer_value`
  (802–816), `saturate` (818–824), `observe` (828–836), `apply` (838–918),
  `native` (921–1191), `under_lambda` (1194–1200), `show` (1208–1297).
- `idyll-eval/tests/spec.rs` (agreement with Glade and Silo; never stuck),
  `tests/thunk.rs` (forced once, steps), `tests/codata.rs`,
  `tests/machines.rs`, `tests/watched.rs`.
- `IdyllBoot/src/Machine.idl` (the machine, transition for transition,
  with its step count), `IdyllBoot/src/World.idl`;
  `compiler/idyllic/tests/boot.rs:2286–2330` (`boot_evaluates_as_idyll_eval`,
  the step at which a run runs out), `3358–3363`.
- `compiler/idyllic-world/src/lib.rs`: `OPERATIONS` (22–76), `Arg`,
  `Answer` (79–109), `Stop` (158–166), `World::live`, `World::captured`
  (188–206), `perform` (323–523: `exit` 373–378, the FFI 444–449, `fail`
  512, `abort` 513–519).
- `compiler/idyllic-typecheck/src/core.rs` (`Core`, `CaseAlt`, `OpClause`,
  `CoMethod`), `src/lib.rs:1917–1937` (`RecDef`), `1995–2012`
  (`TypeCheckResult::program`, `ran_main`), `src/handlers.rs:79–94`
  (`OpInfo`).
- `TUTORIAL.md`: *How programs run*, *Erasure*, *Effects*, *Not going on,
  going on twice*, *Threads*.
- `lib/Std/src/Thunk.idl`, `Thread.idl`, `Stm.idl`, `Ref.idl`,
  `Collections/Mut/Array.idl`.
- Glade: "continuation resumed more than once" (§9.15), its in-place
  mutable arrays (§14.9.9), and its refusal to lower a goal or a grade-`0`
  box, as the conformance programs of this chapter show.
- §6 (Core), §7.13 and §8.8 (erasure), §9.8, §9.12, §9.13, §9.15
  (handlers, the world), §10 (thunks), §13.1.3 and §13.7.5 (budgets), §14
  (natives, the world, endings, threads, agreement).
