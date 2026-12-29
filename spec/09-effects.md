# 9. Effects, rows, handlers, `Div`

**Status: draft.** The dynamic meaning of handlers is chapter 12, which
waits on a decision ([semantics-choice.md](semantics-choice.md)); §9.15
describes it informally and is **informative until §12**.

What a function does besides give its result is in its type: `A -> B ! ε`
is a function from `A` to `B` that may have the effects in the **row** `ε`.
This chapter defines effect declarations (§9.2), rows (§9.3), computation
types (§9.4), how terms get their effects (§9.5–§9.7), handlers (§9.8),
effect polymorphism (§9.9), effect aliases (§9.10), `Div` and the purity
of types (§9.11), operations resumed more than once (§9.12), the effects
the runtime handles and `main` (§9.13), and threads (§9.14).

The typing judgment is that of §7.1, `Γ ⊢ M : A ! ε`,
with the grades of §8. `Γ ⊢ M : A` abbreviates `Γ ⊢ M : A ! {}`.

## 9.1 Rows and their kinds

There are two kinds of row, both built-in types (§6.3; `Effect : Type 0` by T-LitTy, §7.3.2):

- `Effect`, the kind of a row whose operations are each resumed **at most
  once**;
- `Effect []` (the box `Effect [ω]`, §8.6), the kind of a row that may hold
  operations resumed **any number of times** (`@many`, §9.2).

$$
\dfrac{}{\Gamma \vdash \mathsf{Effect} \le \mathsf{Effect}\,[\omega]}
\;\textsf{(E-KindSub)}
$$

A row of kind `Effect` is accepted wherever one of kind `Effect []` is; not
the other way round. `Effect`, `Effect []` and every row live in `Type`
(§7.3) and are erased (§7.13, §8.8).

An **effect** is a term `E ā` where `E` is a declared effect (§9.2) or the
built-in `Div` (§9.11), applied to all its parameters. Its **head** is `E`.

## 9.2 Effect declarations and operations

### 9.2.1 Syntax

```
effectDecl ::= attr* 'effect' upperIdent effParam* 'where' opBlock
             | attr* 'effect' upperIdent effParam* '=' row        -- an alias, §9.10
effParam   ::= lowerIdent | '(' lowerIdent ':' term ')'
opBlock    ::= ⟨{⟩ (opSig (⟨;⟩ opSig)*)? ⟨}⟩
             | '{' (opSig (';' opSig)*)? '}'
opSig      ::= cfgAttr* ('@many')? lowerIdent ':' term
```

An operation whose `@cfg` does not hold is not one (§13). An effect may
have no operations (`effect Mut where`): it can then be performed only by
natives of the runtime and handled by no handler (§9.8 H1).

### 9.2.2 Typing an effect declaration

An effect declared with parameters `p₁ : K₁, …, pₙ : Kₙ` (a parameter with
no kind is of kind `Type`; each kind is checked under the parameters
before it) is the constant

$$
\dfrac{0\cdot\Gamma, \overline{p_j :^{0} K_j}_{j<i} \vdash K_i \;\mathsf{type} \qquad \kappa = \begin{cases}\mathsf{Effect}\,[\omega] & \text{some operation is } \texttt{@many}\\ \mathsf{Effect} & \text{otherwise}\end{cases}}
      {E : (p_1 :^{\omega} K_1) \to \cdots \to (p_n :^{\omega} K_n) \to \kappa}
\;\textsf{(E-Decl)}
$$

The effect's parameters are explicit and unrestricted; its kind records
whether a handler may resume one of its operations more than once.

### 9.2.3 Typing an operation

An operation `op : T` of effect `E p̄` is checked with the parameters in
scope (`T` is generalised over the lower-case names it binds for itself,
§11.3.10). `T` must be, after any leading implicit binders, a function type of
**at least one explicit argument** whose final result is **pure** (written
with no `!`):

```
T  =  {ȳ : K̄'} → (x₁ :^{ρ₁} A₁) → … → (xₘ :^{ρₘ} Aₘ) → R        m ≥ 1, R not a computation type
```

The operation is then the constant

$$
\dfrac{T \text{ has the form above}}
      {op : \{\overline{p :^{0} K}\} \to \{\overline{y :^{0} K'}\} \to (x_1 :^{\rho_1} A_1) \to \cdots \to (x_m :^{\rho_m} A_m) \to R \mathbin{!} E\,\bar p}
\;\textsf{(E-Op)}
$$

The effect's parameters come first, implicit and erased; then the
operation's own implicit binders; then its explicit arguments, at the
grades written or defaulted as any binder in the module's mode (ω, or `1`
in a `@linear` module, §8.4.4; never worked out, since an operation has no
equations); the effect is on the **last** arrow only. A `T` of any other
form **must** be refused ("op is not an operation's type"): a bare type
(`ask : Int`), or a result that has a row of its own (`ask : () -> Int !
Div`). The operation's **arity** is `m`: it is performed once it has all
`m` explicit arguments.

An operation is **multi-shot** if declared `@many`, and **one-shot**
otherwise.

**Strict positivity.** An effect is made of what its operations take, as a
data type is of its fields; what an operation gives back is supplied by a
handler, and counts as a position to the left of an arrow. An effect **must**
occur only strictly positively in its operations' argument types and
**must not** occur in their result types (strict positivity, §6.9): otherwise a
handler could answer a computation with itself.

```idris
data Later (e : Effect) = Later (() -> Int ! e)
effect Next where
  next : () -> Later Next        -- refused: Next is not strictly positive
```

## 9.3 Rows

### 9.3.1 Syntax

```
comp     ::= term ('!' row)?
row      ::= '{' '}'
           | '{' term (',' term)* ('|' term)? '}'
           | rowAtom rowAtom*                       -- a single effect, E a b
rowAtom  ::= upperIdent | qualName | lowerIdent | '(' ')' | '(' term (',' term)* ')'
```

`{}` is the empty row, and so is leaving the `! row` off. A single effect
may be written without braces (`! Div`, `! State Int`); a tuple argument is
written in parentheses (`! State (String, Int)`). After `|` comes a term
for the **rest** of the row (a row variable, usually). In argument position
of a type that takes an effect and no implicit argument, a braced row is
that argument (`Box {Fs}`, `Box {Log | e}`); elsewhere `f {a}` is an
implicit application (§11.5.2).

### 9.3.2 Well-formed rows

Each element of a row is checked to be a row: an effect (§9.1), a row
variable, or a row, of kind `Effect` or `Effect []`. An element whose type
is still unknown is taken to be of kind `Effect`. A row is of kind
`Effect []` if some element is, and `Effect` otherwise.

$$
\dfrac{0\cdot\Gamma \vdash e_i : \kappa_i \quad (\kappa_i \in \{\mathsf{Effect}, \mathsf{Effect}\,[\omega]\}) \qquad 0\cdot\Gamma \vdash \rho : \kappa_0}
      {\Gamma \vdash \{e_1, \ldots, e_n \mid \rho\} : \textstyle\bigvee_i \kappa_i}
\;\textsf{(E-Row)}
$$

### 9.3.3 Normal form and equality

A row is a **set** of effects together with a set of row variables (its
**tails**). Its normal form flattens nested rows, unfolds effect aliases
(§9.10), and identifies two effects that are the same after every solved
metavariable is substituted (an effect applied to a type family is compared
by what the family gives: `E (\b -> Int)`, `E (\x -> Int)` and `E G` with
`G b = Int` are one). Order and repetition do not matter.

$$
\dfrac{\mathrm{labels}(\varepsilon_1) = \mathrm{labels}(\varepsilon_2) \qquad \mathrm{tails}(\varepsilon_1) = \mathrm{tails}(\varepsilon_2)}
      {\Gamma \vdash \varepsilon_1 \equiv \varepsilon_2}
\;\textsf{(Eq-Row)}
$$

**Example.** `{Div, Div} ≡ {Div}`, `{Log, Ask} ≡ {Ask, Log}`.

### 9.3.4 One effect of each head

An operation is told apart by its name, not by its effect's parameters, so
a handler of `State String` around a computation that also had `State Int`
would answer the `get`s of both. Therefore:

$$
\dfrac{\varepsilon \text{ a well-formed row (E-Row)} \qquad E\,\bar a \in \varepsilon \qquad E\,\bar b \in \varepsilon}
      {\Gamma \vdash \bar a \equiv \bar b}
\;\textsf{(E-RowHead)}
$$

A row **must** have at most one effect of each head. Wherever a row is
formed, written or worked out from what a body does, two effects of the
same head are unified (their parameters made equal: `{State _, State Int}`
is the one `State Int`); if they cannot be, the row **must** be refused ("a
row has one State at most"), including `{State s, State t}` for distinct
type variables. Rows being sets, a handler cannot handle one `State Int`
and leave another: two states are one state of a pair, or an effect of
each.

A row variable beside an effect, `{State s | e}`, stands for effects with
**no** `State` in them; §9.9.2 says how that is enforced.

## 9.4 Computation types

`B ! ε` is the type of a computation giving a `B` with effects `ε`. It is
what a function type's codomain is when calling the function has effects:
`(x :^{r} A) → B ! ε` is `(x :^{r} A) → (B ! ε)`. `B ! {}` is `B`.

$$
\dfrac{\Gamma \vdash B : \mathsf{Type}_\ell \qquad \Gamma \vdash \varepsilon : \kappa}
      {\Gamma \vdash B \mathbin{!} \varepsilon : \mathsf{Type}_\ell}
\;\textsf{(E-Comp)}
$$

A function type with no row is a promise that calling it does nothing but
compute. `Lin(B ! ε)` iff `Lin(B)` (§8.10).

## 9.5 The effects of a term

A term's effects are the rows of the calls it makes, as they come. Effects
happen once, where the term is evaluated: they are **not scaled by
grades** (using a result twice does not run its computation twice).

$$
\dfrac{\Gamma, x :^{q} A \vdash M : B \mathbin{!} \varepsilon \qquad q \sqsubseteq r}
      {\Gamma \vdash \lambda x.\,M : (x :^{r} A) \to B \mathbin{!} \varepsilon \;\mathbin{!}\; \{\}}
\;\textsf{(E-Lam)}
$$

Making a function has no effects; its body's effects are what *calling* it
does. Checked against `(x :^{r} A) → B ! ε'`, the body's effects must fit
`ε'` (§9.6) ("effects not allowed" otherwise). Synthesised, the arrow's row
is exactly the body's.

$$
\dfrac{\Gamma_1 \vdash M : ((x :^{r} A) \to B \mathbin{!} \varepsilon) \mathbin{!} \varepsilon_1 \qquad \Gamma_2 \vdash N : A \mathbin{!} \varepsilon_2}
      {\Gamma_1 + r\cdot\Gamma_2 \vdash M\,N : B[N/x] \mathbin{!} \varepsilon_1 \cup \varepsilon_2 \cup \varepsilon}
\;\textsf{(E-App)}
$$

subject to §9.11.3 when `r ≡ 0` or `B` depends on `x`.

$$
\dfrac{\Gamma_1 \vdash M : A \mathbin{!} \varepsilon_1 \qquad \Gamma_2, x :^{q} A \vdash N : B \mathbin{!} \varepsilon_2}
      {\Gamma_2 + q'\cdot\Gamma_1 \vdash \mathsf{let}\ x = M\ \mathsf{in}\ N : B \mathbin{!} \varepsilon_1 \cup \varepsilon_2}
\;\textsf{(E-Let)}
$$

(`q'` as in G-Let, §8.5.4.) The right-hand side runs once, whether or not
`x` is used. If `ε₁` is not empty, `x` is **opaque** to the types: its
value is known only at run time, so the type of `N`, and the type of the
whole `let`, **must not** mention `x` ("the type of this depends on x, whose
definition has effects"). The same holds of `let [x] = M` (§8.6).

$$
\dfrac{\Gamma_0 \vdash M : D\,\bar a \mathbin{!} \varepsilon_0 \qquad \Gamma_i, \ldots \vdash N_i : C \mathbin{!} \varepsilon_i}
      {\ldots \vdash \mathsf{case}\ M\ \mathsf{of}\ \overline{p_i \to N_i} : C \mathbin{!} \varepsilon_0 \cup \textstyle\bigcup_i \varepsilon_i}
\;\textsf{(E-Case)}
$$

Either alternative's effects may happen.

**Effects do not escape their binders.** The effects of a `case`
alternative, a `let` body or a handler clause are said where the variables
bound in it are not in scope; they **must not** mention those variables
("effects known only inside"). An `Exn t` with `t` bound in the
alternative, kept as it is, would be read as whatever is bound in `t`'s
place next.

A variable, literal, lambda, constructor of values, type, grade or row has
no effects.

## 9.6 Subsumption of rows

$$
\dfrac{\mathrm{labels}(\varepsilon) \subseteq \mathrm{labels}(\varepsilon') \qquad \mathrm{tails}(\varepsilon) \subseteq \mathrm{tails}(\varepsilon')}
      {\Gamma \vdash \varepsilon \subseteq \varepsilon'}
\;\textsf{(E-SubRow)}
$$

where an effect of `ε` whose head has exactly one effect in `ε'` is first
unified with it (`Throw String` is the `Throw ?e` allowed).

$$
\dfrac{\Gamma \vdash A \le A' \qquad \Gamma \vdash \varepsilon \subseteq \varepsilon'}
      {\Gamma \vdash A \mathbin{!} \varepsilon \le A' \mathbin{!} \varepsilon'}
\;\textsf{(E-SubComp)}
\qquad
\dfrac{\Gamma \vdash A \le A'}
      {\Gamma \vdash A \le A' \mathbin{!} \varepsilon'}
\;\textsf{(E-SubPure)}
$$

A function type is covariant in its row (G-SubPi, §8.9, compares the
codomains with `≤`): `Int -> Int ! Log` fits `Int -> Int ! {Ask, Log}`. A
pure result fits wherever effects are allowed. A data type that holds its
parameter strictly positively is covariant in it (Sub-Data, §7.6), so a list of
functions may hold functions with smaller rows than its type says; not a
`Ref` or a mutable array.

**Inference (informative).** Where `ε'` has a row variable that is still a
metavariable, the missing effects are added to it, leaving it open for more
(`?e := {Log | ?t}`); several such metavariables are first made one. This is
how the row of a function passed to an effect-polymorphic one is learned:
`compose logged addAsk` is at `{Ask, Log}`. Whatever is still open at the
end of a top-level definition is closed to `{}`.

## 9.7 Performing an operation

Performing an operation is applying it: there is nothing more to type. By
E-Op and E-App, `op a₁ … aₘ` has the row `E p̄` of `op`'s last arrow, with
`p̄` worked out from the arguments and the expected type like any implicit
arguments (§11.5).

**Example.**

```idris
effect Ask where
  ask : () -> Int                -- ask : () -> Int ! Ask

sum3 : () -> Int ! Ask
sum3 u = ask () + ask () + ask ()
```

## 9.8 Handlers

### 9.8.1 Syntax

```
handle   ::= 'handle' term 'with' clauses
clauses  ::= ⟨{⟩ clause (⟨;⟩ clause)* ⟨}⟩ | '{' clause (';' clause)* ';'? '}'
clause   ::= lowerIdent cparam* '->' term          -- 'return' x, or op x₁ … xₘ k
cparam   ::= lowerIdent | '_' | '(' (lowerIdent | '_')+ ':' gradeAnn? term ')'
```

A clause named `return` is the **return clause**; every other clause is an
**operation clause**, named by its operation (resolved as any name, §5).

### 9.8.2 Static requirements

For `handle M with cs` the following **must** hold, or the term is refused:

- **(H1)** `cs` has at least one operation clause ("this handler handles
  nothing"), and all its operation clauses are for operations of **one**
  effect `E` ("one handler, one effect"). A clause name that is not an
  operation is refused.
- **(H2)** Every operation of `E` has exactly one clause ("the handler does
  not handle every operation"; a second clause for one is refused).
- **(H3)** The return clause, if any, has one parameter; the clause of an
  operation of arity `m` has `m + 1` parameters (the arguments, then the
  resumption).
- **(H4)** `E`'s parameters `ā` are read off the row of `M`: `M`'s row has
  at most one effect of head `E` (§9.3.4), and that is `E ā`. If it has
  none and its row is closed, the handler handles nothing that happens, and
  is checked at parameters that nothing determines yet. Whether it has one
  or none, if its row has tails then, once the enclosing definition is
  checked and every row variable in it is known, the tails **must**
  contribute no effect of head `E` other than `E ā` itself, and each tail
  that is a row variable of the context **must** be known to have no effect
  of head `E` (§9.9.2): otherwise the handler would also answer the
  operations of an `E` the variable stands for, at its own parameters ("e
  may stand for effects that include E").

### 9.8.3 The typing rule

Let `M`'s row be `ε_M = {E ā} ∪ ε_rest` (or `ε_rest` if `E` does not occur),
and let `op_i : {p̄}⁰ → {ȳ_i : K̄_i}⁰ → (x̄_i :^{ρ̄_i} Ā_i) → R_i ! E p̄` be
`E`'s operations, read at `ā`.

$$
\dfrac{
  \begin{array}{c}
  \Gamma_0 \vdash M : B \mathbin{!} \varepsilon_M
  \qquad
  \Gamma_r, x :^{q} B \vdash N_r : C \mathbin{!} \varepsilon_r \quad q \sqsubseteq 1
  \\[4pt]
  \text{for each } i:\quad
  \Gamma_i,\ \overline{y_i :^{0} K_i},\ \overline{x_i :^{q_i} A_i},\ k :^{p_i} ((y :^{1} R_i) \to C \mathbin{!} \varepsilon_k) \vdash N_i : C \mathbin{!} \varepsilon_i
  \quad \bar q_i \sqsubseteq \bar\rho_i
  \quad p_i \sqsubseteq 0..1 \text{ unless } op_i \text{ is } \texttt{@many}
  \\[4pt]
  \varepsilon_h = \varepsilon_{rest} \cup \varepsilon_r \cup \textstyle\bigcup_i \varepsilon_i
  \qquad
  \varepsilon_h \subseteq \varepsilon_k
  \end{array}}
  {\Gamma_0 + \Gamma_r + \omega\cdot\textstyle\sum_i \Gamma_i \vdash \mathsf{handle}\ M\ \mathsf{with}\ \mathsf{return}\ x \to N_r;\ \overline{op_i\ \bar x_i\ k \to N_i} : C \mathbin{!} \varepsilon_h}
\;\textsf{(E-Handle)}
$$

Read clause by clause:

- **The return clause** binds `x : B` at grade **`1`**: the clause uses the
  handled computation's value exactly once (a `()` may go unused, G-LamUnit),
  and a grade written on it must be `1`. Without a return clause the
  handler's value is `M`'s, `return x -> x`, and `B ≤ C` is required.
- **An operation clause** binds the operation's own implicit arguments at
  grade `0`, its arguments `x̄_i` at the **grades the operation takes them
  at** (`ρ̄_i`; a grade written on a clause parameter must equal it, and a
  type written must equal the operation's), so a clause must use an
  argument as the operation's type says, `_` included. To let a handler
  leave an argument unused, or use it more than once, the operation must
  take it so.
- **The resumption** `k` takes the operation's result, at grade `1` (any
  value can be given to it), and gives what the whole `handle` gives, with
  the effects `ε_k` of resuming. Handlers are **deep**: resuming runs the
  rest of `M` under the same handler, so `ε_k` is the handle expression's
  own row `ε_h` (or more: claiming more than it does is sound, as a clause
  that gives back a function performing the handled effect itself needs).
- **How often a clause resumes is `k`'s grade `p_i`**, which is not written
  but worked out from the clause's uses of `k` (`0` for an exception, `1`,
  `0..1`, or more); a grade written on `k` is taken as given. More than
  `0..1` **must** be refused for a one-shot operation ("op is resumed more
  than once") **[D-9.2]**.
- **Usage.** What `M` and the return clause use of what is around the
  handler is used once (as it runs once) **[D-9.1]**; a clause runs as often
  as its operation is performed, so what the operation clauses use is used
  ω times.
- **Effects.** The handle expression has `M`'s effects other than `E ā`,
  and the clauses' effects.

If some clause may resume its operation more than once, nothing of a linear
type that `M` or the return clause uses from around the handler may be
held there (G-LinMany, §9.12).

**Example.**

```idris
handle sum3 () with
  ask _ k -> k 10                 -- 30 : Int

effect Fail where
  fail : () -> Int

handle safeDiv 7 0 with
  return x -> x
  fail _ k -> 0                   -- k is not resumed: an exception
```

## 9.9 Effect polymorphism

### 9.9.1 Row variables

A row may end in a variable that stands for whatever else there is. A
lower-case name in a row of a signature that the signature does not bind is
bound implicitly at kind `Effect` (§11.3.10), like any such name:

```idris
twice : (() -> Int ! e) -> Int ! e     -- twice : {e : Effect} -> (() -> Int ! e) -> Int ! e
```

A row variable of kind `Effect` stands only for rows whose operations are
one-shot, which lets code polymorphic in it keep its continuations on a
stack. An effect of kind `Effect []` (one with a `@many` operation) **must
not** be given for it ("these effects may be resumed more than once"). A
function that takes such effects binds its variable at `Effect []`, which
takes the others too (E-KindSub):

```idris
twiceM : {e : Effect []} -> (() -> Int ! e) -> Int ! e
```

One row variable is enough for a function that runs two others: `compose :
(b -> c ! e) -> (a -> b ! e) -> a -> c ! e` is at the union of what both
do (E-SubRow).

### 9.9.2 What is beside a row variable

For a function type that binds a row variable `ρ`, `(ρ : κ) → C`, the
effects that occur in a row of `C` together with `ρ` as one of its tails are
**beside** `ρ`: `State s` is beside `e` in `(body : () -> a ! {State s |
e}) -> ..`.

$$
\dfrac{\Gamma \vdash F : (\rho :^{0} \kappa) \to C \qquad L \text{ beside } \rho \text{ in } C \qquad \Gamma \vdash \varepsilon : \kappa \qquad \mathrm{head}(L) \notin \mathrm{heads}(\varepsilon) \qquad \forall \sigma \in \mathrm{tails}(\varepsilon):\ \mathrm{head}(L) \in \mathrm{beside}_\Gamma(\sigma)}
      {F\,\{\varepsilon\} \text{ is allowed}}
\;\textsf{(E-RowInst)}
$$

Every instantiation of `ρ` is a row with no effect of the heads beside it
(otherwise the result rows would have two of one head, §9.3.4), and each
row variable of the context in it must itself be known to have none. Inside
the function, `ρ` is in the context with its beside set, and is known to
have none of those heads. That is what H4 (§9.8.2) consults: a handler of
`State` around something whose row ends in `e` is accepted where the
signature puts `State` beside `e` (`runState : s -> (() -> a ! {State s |
e}) -> (a, s) ! e`), and refused where it says nothing of it (`(() -> Int !
e) -> Int ! e`), since a caller could give that `e` a `State String`.

## 9.10 Effect aliases

`effect A p₁ … pₙ = row` names a row. It is an ordinary definition of a
term of kind `Effect` (or `Effect []`, if what it names has a `@many`
operation), with its parameters taken at ω and of kind `Type` unless
written:

```
effect St s = {State s, Div}      ≡      St : (s :^ω Type) → Effect
                                         St s = {State s, Div}
```

An alias may be used wherever a row or an effect may, including as an
element of a row (`! {App | e}`), and is unfolded in a row's normal form
(§9.3.3). An implementation should show the alias's name where it was
written.

## 9.11 `Div`, totality and purity

### 9.11.1 `Div`

`Div : Effect` is built in and has no operations: it is the effect of
maybe never finishing. No handler can handle it (H1); only the runtime
does (§9.13).

- A recursive definition that the termination checker of §7.10 does not see
  ending **must** have `Div` on the arrow its recursion goes round
  (refused otherwise: "f may not terminate"). Calling a function with `Div`
  has `Div` (E-App), so it spreads.
- A recursion that goes round only inside a lambda whose own type says `!
  Div` needs no `Div` of its own (the call runs only where the lambda is
  applied). Such a definition, and any definition with `Div`, is not
  unfolded in a type.
- `@terminating`, on the line before a definition's signature (or before
  an `instance`), vouches that it ends: it is then checked as if total. It
  is a promise nothing checks; a `@terminating` definition is still not
  computed inside a type (§7.10.7). A call of one counts as pure, so it may
  be given as an erased argument (E-PureArg), where a promise that does not
  hold yields a false proof **[D-7.3]**.
- A trait method that may not end says `! Div` in the trait.
- The natives `Std.Thunk.fix` and the runtime's knot-tying operations have
  `Div` (§10).

### 9.11.2 Definitions with effects

A definition that is not a function says its effects with its type,
`total : Int ! Div`. It is evaluated once, before whatever uses it, and may
never have a value; so a use of it has its effects too, as if it were
called there, and a pure definition **must not** be made of one ("effects
not allowed"). With no signature, its type shows what it was found to do
(`half : Int ! Abort`). Because it is evaluated when the program starts, a
handler around a use of it comes too late to catch what it does.

### 9.11.3 What must be pure

Nothing with effects gets into a type. A type is checked by computing it,
so a type with `Div` might never finish being checked, and a type with any
other effect would not be the same type twice. "Pure" also means "cannot
fail": a term that stops the program would be, to the types, a value of any
type, so what can fail at run time has an effect that says so (`arrayGet :
.. ! Abort`).

$$
\dfrac{\Gamma \vdash A : \mathsf{Type}_\ell \mathbin{!} \varepsilon \qquad \varepsilon \not\equiv \{\}}
      {\text{refused: a type must be pure}}
\;\textsf{(E-PureType)}
$$

$$
\dfrac{\Gamma \vdash M : (x :^{r} A) \to B \qquad \Gamma \vdash N : A \mathbin{!} \varepsilon \qquad (r \equiv 0 \text{ or } x \in \mathrm{fv}(B)) \qquad \varepsilon \not\subseteq \{\}}
      {\text{refused: an erased (or depended-on) argument must be pure}}
\;\textsf{(E-PureArg)}
$$

$$
\dfrac{\Gamma \vdash M : A \mathbin{!} \varepsilon \qquad \varepsilon \not\subseteq \{\}}
      {\text{refused: } [M] : A\,[0]}
\;\textsf{(E-PureBox)}
$$

These make an erased proof trustworthy (§8.8). A `let` whose right-hand
side has effects gives the types a variable, not its value (E-Let).

**Note.** Dividing by zero and writing past the end of an array still stop
the program without an effect: what they would give is an `Int` or an
array, types with values anyway, so stopping proves nothing that was not
so.

## 9.12 Resumed more than once

An operation is resumed at most once unless it is declared `@many`; the
declaration is on the operation, not the handler, because compiled code
needs it where the operation is performed, which knows nothing of the
handler: a one-shot continuation can live on the stack, a multi-shot one on
the heap.

A row **is many** if it contains an effect of kind `Effect []` or a row
variable of that kind. A handler that resumes twice runs the rest of the
computation twice, each time with the same values; so (G-LinMany, §8.10.2):

$$
\dfrac{\Gamma, x :^{q} A \vdash N : B \mathbin{!} \varepsilon \qquad \mathsf{Lin}(A) \qquad \varepsilon \text{ is many}}
      {\text{refused: } x \text{ held where an operation may be resumed more than once}}
\;\textsf{(E-LinMany)}
$$

and likewise for an argument of a linear type given before an argument
whose computation is many, for a function whose body is many using a
variable of a linear type from around it, and for a `handle` one of whose
clauses resumes more than once using a variable of a linear type from
around it in its body or return clause. A linear value made *after* the
operation, or in a branch that performs none, is fine.

## 9.13 The world and `main`

### 9.13.1 The effects the runtime handles

`Std.Eff` (in the prelude) declares the rows

```idris
effect Runtime = {Console, Stdin, Terminal, Fs, Process, Net, Random, Entropy, Time, Test, Log, Mut, Div, Thread}
effect Eff = {Console, Stdin, Terminal, Fs, Process, Net, Random, Entropy, Time, Test, Abort, Log, Mut, Div, Thread}
```

Their effects are declared in `Std` as ordinary effects (`Div` is built
in); an operation of one of them that no handler of the program's own
takes is performed by the runtime. A handler of the program's own may take
any of them instead.

| Effect | Operations (types as declared in `Std`) |
| --- | --- |
| `Console` | `putStr`, `putErr : String -> ()`, `readLine : () -> Maybe String` |
| `Stdin` | `readExact : Int -> Maybe String` |
| `Terminal` | `rawMode : Bool -> Bool`, `readKey : () -> TerminalEvent`, `terminalSize : () -> (Int, Int)` |
| `Fs` | `readToString`, `readBytes`, `writeBytes`, `writeString`, `appendString`, `removeFile`, `createDir`, `createDirAll`, `removeDir`, `removeDirAll`, `rename`, `copy`, `listDir`, `exists`, `isFile`, `isDir`, `metadata` (strings and bytes at ω) |
| `Process` | `exit`, `currentPid`, `currentExe`, `currentDir`, `argv`, `getEnv`, `setEnv`, `removeEnv`, `isTerminal`, `spawnCaptured`, `spawnInherited`, and the `ffi…` operations of `Std.Ffi` **[D-9.3]** |
| `Net` | `tcpListen`, `tcpConnect`, `tcpAccept`, `tcpRead`, `tcpWrite`, `tcpClose`, `tcpTimeout`, `tcpLocalPort`, `netResolve`, `tlsConnect`, `tlsAccept` |
| `Random` | `nextInt : () -> Int`, `intBetween : Int -> Int -> Int`, `nextSeed : () -> Int` |
| `Entropy` | `secureBytes : Int -> Array UInt8` |
| `Time` | `now`, `monotonic : () -> Int`, `sleep : Int -> ()` |
| `Test` | `fail : String -> ()` |
| `Abort` | `abort : {a : Type} -> (message : [1] String) -> a` |
| `Log` | `logAt : Int -> String -> ()` |
| `Mut` | none a handler can take: the natives `newRef`, `getRef`, `setRef` |
| `Thread` | none a handler can take: the natives of `Std.Thread` and `Std.Stm` |
| `Div` | none (§9.11) |

The exact operation types are those of `lib/Std/src` (`Console.idl`,
`Terminal.idl`, `Fs.idl`, `Process.idl`, `Net.idl`, `Random.idl`,
`Time.idl`, `Test.idl`, `Exn.idl`, `Log.idl`, `Ref.idl`, `Thread.idl`); this
table is informative. What the runtime does for each is §15/§16.

### 9.13.2 The program's effects

A program is a module with a final expression, or with a `main` (§1, §5).

$$
\dfrac{\Gamma \vdash M : A \mathbin{!} \varepsilon \qquad \varepsilon \subseteq \mathsf{Eff}}
      {M \text{ may be a program's expression}}
\;\textsf{(E-Program)}
$$

The effects a program's top level may still have are those of `Eff` (or,
where no `Eff` is in scope, `Div` alone); any other is refused ("unhandled
effects"). A row variable still open at the top is closed to `{}`.

$$
\dfrac{\Gamma \vdash \mathit{main} : (x :^{r} \mathsf{()}) \to \mathsf{()} \mathbin{!} \varepsilon \qquad \varepsilon \subseteq \mathsf{Eff}}
      {\mathit{main} \text{ is a program's entry}}
\;\textsf{(E-Main)}
$$

`main` takes `()` and gives `()` and may have at most the effects in `Eff`:
`main : () -> () ! Eff`. Its type must be a function type itself: one whose
own value has effects (`main : (() -> () ! Eff) ! Abort`) is refused ("main
has the wrong type"). Without a signature its effects are inferred, then
held to E-Main. A program with a `main` and no expression runs `main ()`.

## 9.14 Threads

`Std.Thread` and `Std.Stm` give the runtimes' green threads and
transactions. As far as typing goes:

- Starting, awaiting, cancelling a thread, and a channel's sending and
  receiving are natives of effect `Thread`; `Thread` has no operation a
  handler can take.
- `spawn : {a : Type} -> (() -> a ! Eff) -> Task a ! Thread`: a spawned
  function starts with no handlers, so its row must fit `Eff`; an effect
  that only a handler of the spawning thread handles cannot reach it (a type
  error by E-SubRow), and one it handles itself it may use.
- What crosses to another thread is copied and taken at ω (`send : {a :
  Type} -> (ch : [] Channel a) -> a -> () ! Thread`), so by G-LinInst no
  value of a linear type is ever sent (§8.10.4). `Task a`, `Channel a`,
  `TVar a` are handles and may be shared. A `Ref` that would cross is
  refused at run time, not by the types.
- `atomically : {a : Type} -> (() -> a ! Stm) -> a ! {Thread, Div}`: a
  transaction has only `Stm`, so it cannot print or spawn and may be run
  again on a conflict. `Stm`'s operations are never resumed (`atomically`
  and `orElse` handle them).
- A handler cannot go to another thread. A guest started with
  `spawnHosted` asks its host to perform operations through `remote :
  {r : Type} -> {e : Effect} -> (p : [] Remote e) -> (() -> r ! e) -> r !
  Thread`; `Remote`'s row is of kind `Effect`, so an effect with a `@many`
  operation has no host. What is asked and answered crosses threads and is
  taken at ω, so an operation that takes its argument at `[1]` (as
  `putStr` does) cannot be forwarded.

## 9.15 Dynamic meaning of handlers (informative until §12)

This section explains; §12 will define.

- Performing an operation `op v̄` finds the **nearest enclosing** handler
  with a clause for `op` (handlers answer by name). The computation from the
  operation up to and including that handler becomes the **resumption**
  `k`. The clause runs in place of the whole `handle` expression, with the
  operation's arguments and `k`.
- Calling `k v` answers the operation with `v` and goes on with the rest of
  the handled computation, **under the same handler** (deep handlers); the
  value it comes to is what the handler's clauses would make of it, so `k v`
  is of the handle expression's type.
- When the handled computation finishes with a value, the return clause
  runs with it, in place of the `handle`.
- A clause that does not call `k` discards the rest of the computation: an
  exception. A multi-shot clause may call `k` several times; each runs the
  rest from the same point.
- An operation with no handler in the program is performed by the runtime
  (§9.13). The reference interpreter (`idyll-eval`) performs the world's
  operations through its `World`; the runtimes' are §15, §16. A one-shot
  resumption called a second time stops the program on Glade and Silo
  ("continuation resumed more than once"), which [D-9.2] makes reachable.
- An `abort` unhandled writes its message to standard error and exits with
  status 1; a thread that aborts fails, and awaiting it fails with the same
  message.

## Sources

- `compiler/idyllic-typecheck/src/handlers.rs` (declarations, operations,
  `handle`, `Beside`, `RowWant`, `row_kind`, `row_is_many`, `with_row`),
  `elab.rs` (`effects_of`, `close_effects`, `leave_effects`, `check_left`,
  `one_of_each`, `effects_fit`, `check_row`/`row_part`, `apply_to`
  impure-argument check, box-of-0 purity at 2998-3010, `says_div`,
  `leave_type`), `eval.rs:650-760` (`row`, `effect_key`, `row_parts`,
  `comp`, `split_comp`), `unify.rs:31-75` (E-KindSub, E-SubComp,
  E-SubPure), `lib.rs:2720-2795` (`world`, `unhandled`, `check_main`),
  `linear.rs` (`note_held`, `held_in`), `lib.rs:157-290` (`Usage` effects
  unscaled).
- `compiler/idyllic-parser/src/lib.rs` (`effect`, `row`, `braced_row`,
  handle clauses at 3255-3283).
- `IdyllBoot/src/Handlers.idl` (declarations, operations, `withRow`),
  `IdyllBoot/src/Elab.idl` (handle 7840-8040: `HandlerHandlesNothing`,
  `MissingOperations`, `AmbiguousHandler`, `ResumedEffects`,
  `ResumesTooOften` 8208; `EffectTwice`/`MayHaveEffect` 8373-8376).
- `idyll-eval/src/lib.rs:591-730` (deep handlers, `perform`, resumption as
  frames, return clause).
- `lib/Std/src/Eff.idl`, `Exn.idl`, `Ref.idl`, `Thread.idl`, `Stm.idl`,
  `Console.idl`, `Process.idl`, `Ffi.idl`.
- `TUTORIAL.md`: Effects (Rows, Div, Types are total, Your own effects, Not
  going on going on twice, Effect polymorphism, Functions with different
  effects, Naming a row, The world and main, Secure randomness, Threads);
  What's missing ("More of effects").
- Audit notes (verified on this branch): TC-2 and TC-5 are refused here;
  the `k1` program of TC-4 is accepted ([D-9.2]); STD-14 ([D-9.3]);
  `@terminating` with an erased proof is [D-7.3].
