# 8. Grades, boxes and linearity

**Status: draft.**

Every binder of Idyll carries a **grade**: how many times the term in its
scope may use the bound variable. Grades are what let a type say that a
file handle is closed exactly once, that an argument is never looked at at
run time, or that a mutable array is never shared. This chapter defines the
grade algebra (§8.1), grade terms and grade polymorphism (§8.2), graded
contexts and their operations (§8.3), where binders get their grades
(§8.4), the graded typing rules (§8.5), boxes (§8.6), grades in types
(§8.7), erasure (§8.8), subsumption by grade (§8.9) and linear types
(§8.10).

The rules of this chapter refine the typing judgments of §7.1: a derivation of
`Γ ⊢ M : A` in §7 is a derivation here once the grades in `Γ` are read as
the uses `M` makes of each variable (§8.3). Effects (`! ε`) are carried
through unchanged; §9 defines them. Where a rule below omits the effect
row, it is the union of the rows of its premises (§9.5).

The algebra is Granule's `Interval (Ext Nat)` semiring [Orchard et al.],
the pairing of a use grade with a type grade is Gerty's, and the default
grade of an unannotated binder follows Idris 2's ω.

## 8.1 The grade algebra

### 8.1.1 Extended naturals

Let **ℕ∞** = ℕ ∪ {∞}, ordered as ℕ with ∞ above every natural number.
Addition and multiplication on ℕ∞ are those of ℕ, extended by

```
a + ∞ = ∞ + a = ∞
0 · ∞ = ∞ · 0 = 0
a · ∞ = ∞ · a = ∞          (a ≠ 0)
```

`0 · ∞ = 0` is deliberate: an erased position erases everything in it,
which is what makes a type argument free (§8.8).

An implementation represents the naturals in finitely many bits. A sum or
product that does not fit **must** saturate to ∞; it must not wrap or fail.
The bound past which it saturates is implementation-defined but must be at
least 2^62 **[D-8.1]**.

### 8.1.2 Grades

A **grade** is a non-empty interval of use counts,

```
g ::= lo..hi        lo, hi ∈ ℕ∞,  lo ≤ hi
```

read as "used at least `lo` and at most `hi` times". The constants with
names are:

| Grade | Interval | Reading |
| --- | --- | --- |
| `n` (a numeral) | `n..n` | exactly `n` times; `0` erased, `1` linear |
| `∞` (also `inf`) | `∞..∞` | exactly infinitely many times |
| `0..1` | | at most once (affine) |
| `1..∞` | | at least once (relevant) |
| `0..∞`, written `[]` | | any number of times (unrestricted, ω) |

A grade `lo..hi` is **exact** when `lo = hi`. Throughout, **ω** names
`0..∞`.

**Note.** `∞` alone is the exact grade `∞..∞`, not ω: no finite number of
uses fits it (§8.1.4), so a binder of grade `∞` can be used only where the
use is itself counted `∞` times, e.g. by a parameter of grade `∞`. The
unrestricted grade is `[]` (or `0..∞`).

### 8.1.3 Operations

For `g₁ = a..b` and `g₂ = c..d`:

```
g₁ + g₂   = (a + c)..(b + d)                  uses in two subterms
g₁ · g₂   = (a · c)..(b · d)                  uses scaled through a binder
g₁ ⊔ g₂   = min(a, c)..max(b, d)              either of two alternatives
↑g₁       = max(a, 1)..max(b, 1)              at least once
```

Because every end point is non-negative, end-point-wise multiplication is
interval multiplication.

`(Grades, +, 0, ·, 1)` is a commutative semiring: `+` and `·` are
associative and commutative, `0` is the unit of `+` and annihilates `·`,
`1` is the unit of `·`, and `·` distributes over `+`. `⊔` is the least grade
containing both operands; `↑g` is how often something is used that is
computed once even if its value is used `g` times, possibly none (§8.5.4).

### 8.1.4 Order

The order on grades is containment:

```
a..b ⊑ c..d   ⇔   c ≤ a  and  b ≤ d
```

`q ⊑ r` reads "a usage `q` **fits** a grade `r`": every count `q` might be
is one `r` allows. On exact grades `⊑` is equality, so a bare `2` means
"exactly twice", not "up to twice". Every grade fits ω. `+` and `·` are
monotone in `⊑` in each argument (`q ⊑ r` implies `q + s ⊑ r + s` and
`q · s ⊑ r · s`), which is what makes checking a symbolic grade term by
term sound (§8.2.4).

$$
\dfrac{c \le a \qquad b \le d}
      {a..b \sqsubseteq c..d}
\;\textsf{(G-Fits)}
$$

**Example.** `1 ⊑ 0..1`, `0..1 ⊑ 0..5`, `0..1 ⋢ 1`, `2 ⋢ 0..1`, `0 ⋢ 1..∞`,
`g ⊑ ω` for every `g`.

### 8.1.5 Printing

An implementation that prints a grade **should** print an exact grade `n..n`
as `n` and any other as `lo..hi`, with `∞` for infinity.

## 8.2 Grade terms

### 8.2.1 Syntax

Grades are terms of the built-in type `Grade` (§6.3, T-LitTy §7.3.2). There is no separate
grammar for them: a grade is any term elaborated against `Grade`. The forms
that mean grades are:

```
grade      ::= NUMERAL                 -- n, a natural number
             | '∞' | 'inf'             -- ∞
             | grade '..' grade        -- a range
             | grade '+' grade
             | grade '*' grade
             | lowerIdent              -- a grade variable
             | '(' grade ')'
gradeAnn   ::= '[' grade ']'           -- the binder's use grade
             | '[' ']'                 -- ω
             | '(' grade ',' grade ')' -- use grade, then type grade (§8.7)
boxType    ::= appExpr '[' grade ']'   -- A [r], §8.6
             | appExpr '[' ']'         -- A [ω]
```

`gradeAnn` stands before a binder's type: `(x : [2] Int)`,
`(x : (0, 1) Type)`, `{x : [1] A}`. Precedence and associativity are those
of the operators in §4 (`..` binds looser than `+`, which binds looser than
`*`).

Numerals and `+`, `*` mean grades only where a `Grade` is expected; `1 + 1`
is otherwise an `Int` (§11.4.9, §11.16.4). No other operator is a grade operation: `-`,
`/` and the comparisons are not.

### 8.2.2 Elaboration of grade terms

A grade term `t` is elaborated by checking it against `Grade` (written
`Γ ⊢ t ⇝ r ⇐ Grade`, §11.4.9) in the context `0·Γ`: elaborating a grade uses
nothing (§8.3). The Core forms are `GradeLit(g)`, `GradeAdd`, `GradeMul`
and `GradeRange` (§6.3).

- A numeral `n ≥ 0` is `GradeLit(n..n)`. A negative numeral **must** be
  refused. A numeral too large for the implementation's counts **must** be
  refused (Rust: "grade too large") or saturate **[D-8.1]**.
- `∞` and `inf` are `GradeLit(∞..∞)`.
- `lo..hi` between two constants is `GradeLit(lo'..hi')` where `lo'` is the
  lower end of `lo` and `hi'` the upper end of `hi`; if that interval is
  empty (`lo' > hi'`) the term **must** be refused ("empty range"). Between
  terms that are not both constants it is `GradeRange(lo, hi)`, an opaque
  term that is not computed with **[D-8.2]**.
- `a + b` and `a * b` are `GradeAdd` and `GradeMul` of the elaborated
  operands, when `+`/`*` resolve to integer addition/multiplication or to
  the `Num` methods of those names.
- Any other term of type `Grade` (a variable, an application of a function
  returning a `Grade`, a definition `r : Grade`) is an ordinary term.

### 8.2.3 Normal form

A closed or open grade value is normalised to a **polynomial**: a finite sum
of monomials `c · a₁ · … · aₖ` where the coefficient `c` is a grade
(§8.1.2), each `aᵢ` is an **atom** (a grade variable, an unsolved
metavariable, a stuck term such as an opaque `GradeRange`), monomials are
identified up to the order of their atoms, monomials with coefficient `0`
are dropped, and like monomials are added. A polynomial of one monomial
`1 · a` *is* the atom `a`.

**Conversion of grades.** Two grade values are definitionally equal (§7.5)
iff their normal forms are equal:

$$
\dfrac{\mathrm{nf}(r) = \mathrm{nf}(s)}
      {\Gamma \vdash r \equiv s : \mathsf{Grade}}
\;\textsf{(Eq-Grade)}
$$

So `r + r ≡ 2 * r`, `r * s ≡ s * r`, `(r + 1) * 2 ≡ 2 * r + 2`. Nothing
else is: no equation such as `?m + 1 = 3` is solved, and `r ⊔ s`, `r..s`
with a variable end and the like are atoms.

### 8.2.4 Fitting of symbolic grades

For grade values `q` and `r` with normal forms `Σₘ qₘ·m` and `Σₘ rₘ·m`
(over the union of their monomials, a missing one having coefficient `0`):

$$
\dfrac{r \equiv \omega}
      {q \sqsubseteq r}
\;\textsf{(G-FitsAny)}
\qquad
\dfrac{\text{for every monomial } m:\ q_m \sqsubseteq r_m}
      {q \sqsubseteq r}
\;\textsf{(G-FitsPoly)}
$$

G-FitsPoly is sound for every assignment of grades to the atoms, since `+`
and `·` are monotone (§8.1.4); it is not complete. **Example.** `r ⊑ r +
0..1` (the constant monomial: `0 ⊑ 0..1`; `r`: `1 ⊑ 1`), but `0 ⋢ r` (the
monomial `r`: `0 ⋢ 1`) even though `0 ⊑ r` holds at `r = ω`.

An implementation **may** decide more fits than these (for instance with a
solver, as Granule does); a conforming program must not rely on it. Where an
atom is an unsolved metavariable, an implementation may solve it to make
the fit hold (informative: the Rust checker unifies the two sides).

### 8.2.5 Grade polymorphism

A grade variable is bound as any variable is, at type `Grade`:
`{r : Grade} -> (x : [r] a) -> ..`. It is usually implicit, and then of
grade `0` (§8.4.2): grades are erased (§8.8). A lower-case name used in a
grade position of a signature and bound nowhere is bound implicitly, as any
such name is (§11.3.10).

At each use the variable is instantiated, by the implicit argument given or
found by unification; the checker never solves for a grade variable by
arithmetic (§8.2.3), so a grade that has to be inferred is settled by the
first use that determines it.

**Example.**

```idris
@linear
twice : {r : Grade} -> (Int [r] -> Int) [2] -> Int [r + r] -> Int
twice [f] [x] = f [x] + f [x]           -- x is used 2 * r times: fits r + r
```

## 8.3 Graded contexts

A **graded context** gives each variable its type and a grade:

```
Γ ::= · | Γ, x :^{r} A
```

In a judgment `Γ ⊢ M : A` the grade of `x` in `Γ` is **how much `M` uses
`x`** (its *usage*). Variables `M` does not use have grade `0`. The grades
on binders (`(x :^{r} A) → B`, `λx`) say how much a use is *allowed*; the
rules compare the two with `⊑` where the binder is left (§8.5).

Write `|Γ|` for `Γ` with its grades erased. The operations below are
defined pointwise on contexts with the same `|Γ|`:

```
0·Γ                       every grade 0
r·(Γ, x :^{q} A)    = r·Γ, x :^{r·q} A
(Γ₁, x :^{q₁} A) + (Γ₂, x :^{q₂} A) = (Γ₁ + Γ₂), x :^{q₁+q₂} A
(Γ₁, x :^{q₁} A) ⊔ (Γ₂, x :^{q₂} A) = (Γ₁ ⊔ Γ₂), x :^{q₁⊔q₂} A
Γ ⊑ Δ                     every grade of Γ fits the grade of the same variable in Δ
```

Grades in contexts may be symbolic (§8.2); `r·q`, `q₁ + q₂` are then the
grade terms, normalised. `q₁ ⊔ q₂` of symbolic grades is the monomial-wise
join (each coefficient joined with the other's, a missing one as `0`),
which is an upper bound of both (informative: the Rust checker keeps a join
that mentions a grade still being inferred as a metavariable of its own,
worked out with that grade, §8.4.3).

**Types are checked in `0·Γ`.** Wherever a rule has a premise that a type,
a grade or a kind is well formed, it is in `0·Γ`: describing a term uses
nothing (§8.5.6).

## 8.4 Binders and their grades

### 8.4.1 Where a grade is written

| Written | Binder | Use grade | Type grade (§8.7) |
| --- | --- | --- | --- |
| `(x : [r] A) -> B` | explicit Pi | `r` | ω |
| `(x : (r, t) A) -> B` | explicit Pi | `r` | `t` |
| `{x : [r] A} -> B` | implicit Pi | `r` | ω |
| `{auto x : [r] A} -> B` | auto Pi | `r` | ω |
| `\(x : [r] A) -> M` | lambda | `r` | (refused, §8.7) |
| `f (x : [r] A) = ..` | equation parameter | `r` | as the signature's |
| `op (x : [r] A) k -> ..` | handler clause | must equal the operation's (§9.8) | |

A non-dependent arrow `A -> B` is `(_ : A) -> B` and its binder's grade is
the default (§8.4.2).

### 8.4.2 Default grades

The grade of a binder that writes none is, in order of precedence:

1. an **implicit** binder `{x : A}`: `0`;
2. an **auto** binder `{auto x : A}`: ω;
3. an explicit binder whose type `A` is **linear** (§8.10): `1`, in every
   module;
4. an explicit **constructor field** (an arrow of a constructor's own
   signature): `1`, in every module, except a field whose type holds a type
   variable of the constructor that its result does not show (§8.10.2),
   which is ω **[D-8.8]**;
5. the value a **codata destructor** observes, and the value a record's
   projection reads: `0..1` (§11.9, §11.11);
6. an explicit binder of a **definition's parameter** in a module that is
   not linear: worked out (§8.4.3);
7. otherwise the module's **default grade** `δ`: ω, or `1` in a linear
   module (§8.4.4).

Rule 6 applies to the explicit binders of a definition's signature (the
arrows that its equations' parameters fill, its *spine*) and to the
parameters of a definition without a signature. It does not apply to a
lambda on its own (which keeps `δ`, since its type may have to be another's
exactly, as a handler clause's must), to a function type inside another
type (`(f : Int -> Int) -> ..`: `f`'s own domain keeps `δ`), nor to the
binders of an effect's operations (§9.2).

### 8.4.3 Worked-out grades

A binder covered by §8.4.2 rule 6 gets the **tightest** of `1`, `0..1`, ω
that its uses allow: the first candidate `c` in that order such that the
parameter's usage `q`, with the binder taken at `c` wherever it occurs (a
recursive call's argument, a field of what it matched) and every other
grade still being worked out taken at ω, fits `c`, and every use that
waited on it fits too. If none does, or the usage is not known (the body
failed to check), the grade is ω. It is never `0`: erasing a parameter is
said with `[0]`. A parameter of type `()` keeps ω.

The grade worked out is part of the definition's type, which a caller sees.

$$
\dfrac{q[c/\rho] \sqsubseteq c \qquad c = \min_{\prec}\{\,c \in (1 \prec 0..1 \prec \omega) \mid q[c/\rho] \sqsubseteq c\,\}}
      {\rho := c}
\;\textsf{(G-Settle)}
$$

where `ρ` is the binder's grade, `q` its usage, and `q[c/ρ]` evaluates `q`
with `ρ` at `c` and every other grade being worked out at ω.

**Example.**

```idris
pick : Bool -> Int -> Int -> Int        -- pick : (_ : [1] Bool) -> (_ : [0..1] Int) -> (_ : [0..1] Int) -> Int
pick b x y = if b then x else y

double : Int -> Int                     -- stays Int -> Int: n is used twice
double n = n + n
```

**Note.** Recursion is worked out too: a parameter used in one equation and
handed on unchanged to the recursion in another is used once, so
`plus : Nat -> Nat -> Nat` takes both its arguments at `1`.

The scrutinee of a `case` whose type has fields gets a grade worked out the
same way in a module that is not linear (§8.5.5).

### 8.4.4 Linear modules

A module whose first item is the attribute `@linear` (on a line of its own)
is **linear**: its default grade `δ` is `1`, and nothing in it is worked out
(§8.4.2 rule 6 does not apply). Every declaration group is checked in the
mode of the module it was written in. In the REPL an entry may start with
`@linear`; declarations after it are linear until `:reset`. A compiler
**may** offer an option making every module linear (Rust: `idyllic
--linear`).

An implementation **should** print a type the way the module it is read in
would write it: in a linear module, `(x : Int)` is linear and an
unrestricted binder is printed `(x : [] Int)`.

## 8.5 The graded typing rules

The rules below are the grade parts of the rules of §7 (T-Var, T-Lam,
T-App, T-Let, T-Pi, the `case` rules of §7.7); the premises about types,
conversion and effects are as there. Each is stated for checking or
synthesis alike.

### 8.5.1 Variables

$$
\dfrac{\vdash \Gamma, x :^{0} A, \Gamma'}
      {0\cdot\Gamma,\; x :^{1} A,\; 0\cdot\Gamma' \vdash x : A}
\;\textsf{(G-Var)}
$$

A variable written once is used once. A defined name (top level, or `let`
bound) is a variable like any other; how its uses are charged to what it
uses is §8.5.4.

### 8.5.2 Functions

$$
\dfrac{\Gamma, x :^{q} A \vdash M : B \mathbin{!} \varepsilon \qquad q \sqsubseteq r \qquad 0\cdot\Gamma \vdash A \;\mathsf{type}}
      {\Gamma \vdash \lambda x.\,M : (x :^{r} A) \to B \mathbin{!} \varepsilon}
\;\textsf{(G-Lam)}
$$

The usage `q` of the binder must fit its grade `r` where the binder is left.
When the lambda is checked against a function type its binder takes that
type's grade, and a grade written on the binder must be *equal* to it
(refused otherwise: "binder grade does not match the expected function
type"). When it is synthesised its grade is the written one, else `δ`, else
(a definition's parameter) worked out (§8.4.3). Making a function uses what
its body uses, once: the function itself may then be used as its own binder
allows.

Implicit and auto lambdas, inserted where a term is checked against an
implicit or auto Pi (§11.4.11), follow G-Lam with the Pi's grade.

$$
\dfrac{\Gamma, x :^{q} \mathsf{()} \vdash M : B \qquad q \sqsubseteq 0 \sqcup r}
      {\Gamma \vdash \lambda x.\,M : (x :^{r} \mathsf{()}) \to B}
\;\textsf{(G-LamUnit)}
$$

A variable of type `()` may be used *less* than its grade says (never
more): there is nothing in a `()` to lose. G-LamUnit replaces the fit of
G-Lam for such a binder, and the same relaxation applies wherever a binder
is left (`let [x]`, handler clauses, `case` fields).

### 8.5.3 Application

$$
\dfrac{\Gamma_1 \vdash M : (x :^{r} A) \to B \qquad \Gamma_2 \vdash N : A}
      {\Gamma_1 + r\cdot\Gamma_2 \vdash M\,N : B[N/x]}
\;\textsf{(G-App)}
$$

The function uses its argument `r` times, so everything the argument uses is
used `r` times as often ("grades flow through calls"). The same holds for
implicit and auto arguments, whether written or inserted (but see
**[D-8.6]**).

If `r ≡ 0` the argument is **erased** (§8.8): its Core is marked so, and it
must be pure (§9.11.3).

$$
\dfrac{\Gamma_1 \vdash C\,\overline{M} : (x :^{r} \mathsf{Type}_\ell) \to B \qquad \Gamma_2 \vdash N : \mathsf{Type}_\ell \qquad C \text{ a constructor}}
      {\Gamma_1 \vdash C\,\overline{M}\,N : B[N/x]}
\;\textsf{(G-AppType)}
$$

A type given to a constructor (a type field, a record's field that is a
type) is used nowhere, whatever the field's grade: it has nothing at run
time but its descriptor, which is kept anyway. So an instance may give its
own parameter as an associated type.

**Example.** `\(f : [2] Int -> Int) (x : Int) -> f (f x)` is refused: the
outer `f` is used once, and `f x` is handed to a binder of grade ω, so the
inner `f` is used ω times: `f` is used `1 + ω = 1..∞` times, which does not
fit `2`.

### 8.5.4 `let`

A `let`'s binder has no grade of its own: its uses are charged to its
right-hand side, once per use.

$$
\dfrac{\Gamma_1 \vdash M : A \qquad \Gamma_2, x :^{q} A \vdash N : B \qquad q' = \begin{cases} \uparrow q & \text{calls}(M) \text{ and } q \text{ constant}\\ q & \text{otherwise}\end{cases}}
      {\Gamma_2 + q'\cdot\Gamma_1 \vdash \mathsf{let}\ x = M\ \mathsf{in}\ N : B}
\;\textsf{(G-Let)}
$$

`calls(M)` holds when `M` contains an application or an operation outside
any lambda: such a right-hand side runs once whether or not its value is
used, so `let u = writeOutput s in ..` uses `s` even if `u` is never used
**[D-8.7]**. If `x` is of a linear type, `q ⊑ 0..1` is also required
(§8.10).

$$
\dfrac{\Gamma_1, \overline{f :^{p} A} \vdash \overline{M} : \overline{A} \qquad \Gamma_2, \overline{f :^{q} A} \vdash N : B \qquad s = \begin{cases} 0 & \text{every } q = 0\\ \omega & \text{otherwise}\end{cases}}
      {\Gamma_2 + s\cdot\Gamma_1 \vdash \mathsf{let\ rec}\ \overline{f = M}\ \mathsf{in}\ N : B}
\;\textsf{(G-LetRec)}
$$

A recursive group may call itself any number of times, so if it is used at
all, what it captures is used without restriction.

Several bindings in one `let` are nested lets in dependency order (§11.18):
each right-hand side sees those before it, and a later right-hand side's
use of an earlier binder counts as a use (`let m = new 2 0; a = Wrap m in
..` uses `m` once per use of `a`).

Top-level definitions follow the same rules within a program (a module with
an expression or a `main`): what a definition uses is used once per use of
it. A definition by `let` whose right-hand side has effects is opaque to the
types (§9.11).

### 8.5.5 `case`: fields keep their grade

Matching a value gives its fields **the grade of the value, times the grade
its constructor took them at**. For a constructor
`C : {params} → (y₁ :^{ρ₁} B₁) → … → (yₙ :^{ρₙ} Bₙ) → D ā`:

$$
\dfrac{\Gamma_0 \vdash M : D\,\bar a \qquad \text{for each alternative } i:\ \ \Gamma_i, \overline{y_{ij} :^{q_{ij}} B_{ij}} \vdash N_i : C \quad q_{ij} \sqsubseteq s\cdot\rho_{ij}}
      {\textstyle\bigsqcup_i \Gamma_i \;+\; s\cdot\Gamma_0 \vdash \mathsf{case}\ M\ \mathsf{of}\ \overline{C_i\,\bar y_i \to N_i} : C}
\;\textsf{(G-Case)}
$$

where `s`, the **matched value's grade**, is:

- if `M` is a variable `x` of `Γ` (matching a parameter, as equations do):
  `x`'s binder grade; the match charges `x` at exactly `s`, which fits it;
- otherwise, if `D`'s constructors have no fields (or `D` is a literal
  type): `1`;
- otherwise, in a module that is not linear and `D ā` not linear: worked out
  as §8.4.3 from how the alternatives use the matched value;
- otherwise `δ`, or `1` if `D ā` is linear.

When `D ā` is linear, only its fields of linear types (§8.10) are held to
that: a field of any other type has `s = δ`. Which a field is, is judged by
its type at `ā`, not as the constructor declares it: matching a `Maybe
(MArray Int)`, the field of `Just : a -> Maybe a` is of type `MArray Int`.
A field of a linear type is used at most once in any case, by G-LinUse.

Only one alternative runs, so the alternatives' usages are joined (`⊔`):
**Example.** `if b then x else y` uses `x` and `y` `0..1` times each.

$$
\dfrac{x \text{ is bound at grade } 0 \qquad \Gamma \vdash x : D\,\bar a \qquad D\,\bar a \text{ leaves at most one constructor } C \qquad \Gamma, \overline{y :^{0} B} \vdash N : C'}
      {\Gamma \vdash \mathsf{case}\ x\ \mathsf{of}\ C\,\bar y \to N : C' \quad (x \text{ charged } 0)}
\;\textsf{(G-CaseErased)}
$$

A value of grade `0` is not there at run time, so it can be matched only
where there is nothing to look for: a type with one constructor (a pair, a
record, `Refl`). Matching a value of grade `0` of a type with more than one
constructor **must** be refused ("x has grade 0, but is used once").

**Note.** Matching a value looks at it, which is a use, so a value should
be matchable only where its grade cannot be `0`, or (G-CaseErased) there is
nothing to look at. With `s` the constant `0` the rules above refuse it;
with `s` a grade variable `r`, the match is accepted, and at `r = 0` it
looks at a value that may not be there: one erased by a caller, as a
parameter of the constant grade `0`, may be handed on at `{0}`. Nothing
checks this **[D-8.4]**.

Guards, `if`, equations and `with` are `case`s (§11.3, §11.12) and join the same way.

### 8.5.6 A term isn't charged for its types

$$
\dfrac{0\cdot\Gamma \vdash A \;\mathsf{type} \qquad \Gamma \vdash M : A}
      {\Gamma \vdash (M : A) : A}
\;\textsf{(G-Ann)}
$$

A variable mentioned in a signature, an annotation, a binder's type, a grade
or a kind is not used by the term it describes. *Computing* with a type is
different: a type is a value, and returning or forming one is a use.

$$
\dfrac{\Gamma_1 \vdash A : \mathsf{Type}_i \qquad \Gamma_2, x :^{q} A \vdash B : \mathsf{Type}_j \qquad q \sqsubseteq t \qquad 0\cdot\Gamma \vdash r, t : \mathsf{Grade}}
      {\Gamma_1 + \Gamma_2 \vdash (x :^{r,t} A) \to B : \mathsf{Type}_{\max(i,j)}}
\;\textsf{(G-Pi)}
$$

Forming a function type in a term uses what its domain and codomain use;
the codomain's use of the binder must fit the binder's type grade `t`
(§8.7). G-Pi is T-Pi (§7.4.1) with grades; where the Pi is a
signature or annotation, G-Ann discards its usage.

**Example.**

```idris
\(a : [0] Type) (x : a) -> (x : a)      -- accepted: a is mentioned three times, used none
\(a : [0] Type) -> a                    -- refused: a has grade 0, but is used once
\(a : [2] Type) -> a -> a               -- accepted: forming a -> a uses a twice
```

## 8.6 Boxes

A grade on a binder says how a *function* uses its argument. A **box**
puts a grade on a *value*: `A [r]` is the type of an `A` that may be used
`r` times (Granule's graded modality, written after the type). `A []` is
`A [ω]`, the `!A` of linear logic and Linear Haskell's `Ur A`.

Brackets mean three things, told apart by where they stand:

| Written | Where | What |
| --- | --- | --- |
| `(x : [2] Int)` | before a binder's type | the binder's grade |
| `Int [2]` | after a type | a box type |
| `[e]`, `[x]` | around a term, a pattern | promotion, unboxing |

`A [r]` is an application of `A` to the bracketed `r`, read as a box type
because `A : Type_ℓ` (or `A` is a metavariable that can be a type); it takes
in the whole application before it: `Maybe Int []` is a box of a `Maybe
Int`, `Maybe (Int [])` a `Maybe` of a box. Brackets after a *function* are
an argument: `f [x]` applies `f` to the box `[x]`. `() [r]` is a box of the
unit *type*.

$$
\dfrac{\Gamma \vdash A : \mathsf{Type}_\ell \qquad 0\cdot\Gamma \vdash r : \mathsf{Grade}}
      {\Gamma \vdash A\,[r] : \mathsf{Type}_\ell}
\;\textsf{(G-BoxTy)}
$$

$$
\dfrac{\Gamma \vdash M : A \qquad \neg\mathsf{Lin}(A)}
      {r\cdot\Gamma \vdash [M] : A\,[r]}
\;\textsf{(G-Box)}
$$

**Boxing multiplies**: to build something usable `r` times, everything
inside it is needed `r` times over. Checked against `A [r]`, `r` is given;
synthesised, `r` is a fresh metavariable that the uses of the box must
determine, and a box with nothing to determine its grade **must** be
refused ("could not infer the grade of this box"). A linear value is never
boxed (§8.10). If `r ≡ 0` the content is never computed (§8.8) and must be
pure (§9.11.3).

$$
\dfrac{\Gamma_1 \vdash M : A\,[r] \qquad \Gamma_2, x :^{q} A \vdash N : B \qquad q \sqsubseteq r}
      {\Gamma_1 + \Gamma_2 \vdash \mathsf{let}\ [x] = M\ \mathsf{in}\ N : B}
\;\textsf{(G-Unbox)}
$$

Opening a box uses the box once; inside, `x` has the box's grade. If `M`'s
type is not known to be a box yet, it is made one with a fresh grade and
content type; if it cannot be, the term is refused ("not a box"). `x`'s
value is known to the types (it is `unbox M`) unless `M` has effects
(§9.11).

Elaboration of `[e]` and `let [x] = e` is El-Box-Chk, El-Box-Inf and
El-LetBox (§11.4.8).

A **box pattern** `[x]` may stand in a lambda (`\[x] -> N`, which is `\b ->
let [x] = b in N`), and in place of a parameter of a definition of one
equation all of whose patterns are variables or box patterns (`copy [x] = x
+ x`). It **must** be refused among patterns being matched in a definition
of several equations, or alongside constructor patterns.

**Box grades are exact.** Box types are compared by conversion, grades
included: `A [1]` is not accepted where `A [0..1]` is wanted. There is no
conversion between box grades; open the box and make a new one **[D-8.5]**.

**Note (Std.Collections.Mut).** A read of a linear structure gives the
element back boxed, `a []`, beside the structure: the pair holds a linear
value, so is itself linear and what comes out of it would be used once, and
the box carries its own grade out. That is sound because the element was
given at ω (`write : .. -> (x : [] a) -> ..`): a box never lets anything be
used more often than it was given.

## 8.7 Grades in types

A dependent function's result type can mention its argument, and that is a
use too. So a binder has two grades, Gerty's: in `(x :^{s,t} A) → B`, `s`
counts the function's uses of `x` and `t` the mentions of `x` in `B`.
`[s]` is short for `(s, ω)`; with no grade written, `t` is ω. A mention is
scaled by what it passes through, as a use is (`f n` with `f` of grade-2
domain mentions `n` twice).

The type grade is checked where a function *type* is formed (G-Pi,
§8.5.6). A lambda's binder whose type is being synthesised cannot carry a
type grade: `\(x : (s, t) A) -> ..` **must** be refused, unless the lambda
is checked against a function type (whose `t` it must then equal).

Type grades are compared by conversion (Eq-Grade): `(x :^{s,t} A) → B` and
`(x :^{s,t'} A) → B` are the same type only if `t ≡ t'`.

**Example.**

```idris
(a : (0, 2) Type) -> (x : a) -> a       -- a : Type 1
(a : (0, 1) Type) -> (x : a) -> a       -- refused: a has grade 1 in this type, but the type mentions it 2 times
```

## 8.8 Erasure

A position of grade `0` is never computed. Erasure is what turns grade `0`
from a promise into a fact:

1. An argument for a parameter whose grade is the constant `0` is marked
   erased in Core (`Runtime(Erased, N)`, §6.3; §7.13); a conforming implementation
   **must not** evaluate it (Cut and the runtimes pass a placeholder, §14).
2. The content of a box of constant grade `0` is likewise marked erased.
3. A binder of grade `0` may be used only in types, grades and kinds (in
   `0·Γ`), and as the subject of a G-CaseErased match.
4. Types, grades, kinds and effect rows are never computed at run time,
   whatever grade the binder that holds them has; a type a constructor is
   given (G-AppType) is kept only as a descriptor.
5. Implicit binders default to grade `0`, so type arguments are free.

Because what is erased never runs, its effects would never happen: an
erased argument, the content of a `[0]` box, and an argument a result type
depends on **must** be pure (§9.11.3). This is what makes an erased proof
trustworthy: an erased argument of type `Eq n m` is certainly `Refl`,
because only total, pure code can make one.

**Note.** A grade that is not a constant does not erase: in a function for
any grade `r`, an argument for a parameter of grade `r` is computed even
where `r` is instantiated to `0`. A conforming implementation **may** erase
it; a program must not depend on either.

## 8.9 Subsumption by grade

A function that uses its argument within what is allowed is one that may:
a function type with a tighter grade fits where a looser one is wanted.

$$
\dfrac{r \sqsubseteq r' \qquad \Gamma \vdash t \equiv t' \qquad \Gamma \vdash A \equiv A' \qquad \Gamma, x :^{0} A \vdash B \le B'}
      {\Gamma \vdash (x :^{r,t} A) \to B \le (x :^{r',t'} A') \to B'}
\;\textsf{(G-SubPi)}
$$

where `r ⊑ r'` is decided by §8.1.4 when both are constants and is
conversion `r ≡ r'` otherwise; `≤` is the subtyping of §7.6, which also lets
a computation type with a smaller row fit (§9.6). The domain is compared by
conversion, not contravariantly.

**Example.** `inc : (_ : [1] Int) -> Int` is accepted where `Int -> Int` is
wanted, and `Just inc : Maybe (Int -> Int)` (a data type is covariant in a
parameter it holds strictly positively; not `Ref`, a mutable array, or a
data type with one in it: Sub-Data, §7.6).

There is no subsumption between box types (§8.6) or between type grades.

## 8.10 Linear types

A grade belongs to a binder, and a binder's grade is the module's choice. A
value must sometimes never be shared whatever binder holds it: a mutable
array, written in place, would be seen changing through any other name for
it. So a **type** can be linear.

### 8.10.1 Which types are linear

`Lin(A)` is the least predicate closed under:

$$
\dfrac{}{\mathsf{Lin}(\mathsf{MArray}\,A)}\;\textsf{(G-LinNative)}
\qquad
\dfrac{\mathsf{Lin}(A_i) \qquad T \in \{D \text{ a data type}, \mathsf{Array}, \mathsf{Thunk}\}}
      {\mathsf{Lin}(T\,A_1 \ldots A_n)}
\;\textsf{(G-LinArg)}
$$

$$
\dfrac{D \text{ has a constructor with an explicit field of type } B,\ \mathsf{Lin}(B)}
      {\mathsf{Lin}(D\,\bar A)}
\;\textsf{(G-LinField)}
\qquad
\dfrac{\mathsf{Lin}(A)}{\mathsf{Lin}(A\,[r])\quad \mathsf{Lin}(A \mathbin{!} \varepsilon)}
\;\textsf{(G-LinBox)}
$$

$$
\dfrac{D \text{ has a constructor with an explicit field at a grade other than } 0, \omega \text{ holding a type variable its result does not show}}
      {\mathsf{Lin}(D\,\bar A)}
\;\textsf{(G-LinHidden)}
$$

In G-LinField the data type's parameters are variables (a type that holds
itself is not linear for that); in G-LinHidden "holding" sees through
data-type arguments, boxes, and applications of a type-making variable,
but not through a function type. Natives other than `MArray` are not linear
(`Ref`, `TVar`, `Channel`, `Task` are handles that may be shared). Function
types are never linear **[D-8.3]**.

### 8.10.2 What is required of a linear type

In every module, linear or not:

1. **(G-LinUse)** A variable of a linear type is used at most once, whatever
   its grade: where its binder is left, its usage must fit `0..1` (as well
   as its grade). This holds for `let` binders, for top-level definitions
   within a program, and for what a pattern binds, wherever patterns may be:
   a field (`Just m`, `(m, n)`, a record's `held = m`), of whatever type it
   has once what is matched is known (§8.5.5), and all of what is matched
   (`m -> ..`, `p@(m, n) -> ..`). **[D-8.9]**
2. **(G-LinDefault)** An explicit binder of a linear type that writes no
   grade has grade `1` (§8.4.2 rule 3), so a constructor's field or a
   parameter of one charges what it is given once.
3. **(G-LinNoBox)** `[M]` with `Lin(A)` for `M : A` **must** be refused.
4. **(G-LinInst)** A linear type may be given for a type parameter `a` only
   of something that holds values of `a` at most once. For an implicit
   argument `T` instantiating `{a : K}` in `(a : K) → C`: if `C` has a
   binder at a grade `⋢ 0..1` whose type holds `a` (seeing through data
   arguments and boxes, not function types), then `¬Lin(T)` is required.
   The same holds where `a` makes types (`a : () -> Type`, or `a` applied
   to arguments): each domain of `C` at a grade `⋢ 0..1` that holds `a`,
   with `T` in its place, must not be linear. Refused: `dup : {a : Type}
   -> (x : [] a) -> (a, a)` at `MArray Int`. Allowed: `Pair`, `Maybe`,
   `List` (fields at `1`).
5. **(G-LinHiddenField)** A constructor field whose type holds a type
   variable its result does not show (`MkEx : {a : Type} -> a -> (a -> Int)
   -> Ex`) defaults to ω (§8.4.2 rule 4), and then G-LinInst refuses a
   linear type for it; written with a grade that keeps it to a use, the data
   type is linear (G-LinHidden).
6. **(G-LinTop)** In a library module, no top-level definition is of a
   linear type (any module could use it, and every use is the same value).
   In a program, each is used at most once.
7. **(G-LinMany)** No value of a linear type is *held* where an operation
   that may be resumed more than once may be performed (§9.12): a variable
   of a linear type is not bound around such an operation, no argument of
   one is given before another that performs one, and neither a function
   that performs one nor a `handle` whose clause resumes its operation more
   than once uses a variable of a linear type from around it. A call-once
   function (§8.10.3) is of a linear type, and the Rust compiler does not yet
   hold one to this **[D-8.10]**.

Copying out of a linear value is restricted only for its fields of linear
types: an `Int` beside an array may be used as often as wanted.

### 8.10.3 What linearity guarantees

**Theorem (intended).** In a well-typed program, at any point of its run
each value of a linear type is reachable through at most one live
reference. Consequently an operation that consumes a linear value and gives
it back (`Std.Collections.Mut.Array.write`, `St`'s state) may update it in
place, and no part of the program can observe the difference.

`Std.Collections.Mut` (arrays, vectors, hash maps, union-find, all in
`@linear` modules) and `Std.St` rely on this. The Rust compiler holds to
it for a linear value captured by a partially applied function or a
closure, and for a one-shot resumption captured by a closure, by
G-LinClosure; IdyllBoot does not yet **[D-8.3]**, **[D-9.2]**.

$$
\dfrac{\Gamma \vdash M : (x :^{r} A) \to B \qquad \Gamma' \vdash N : A \qquad \mathsf{Lin}(A) \qquad B \text{ a function type}}
      {M\,N \text{ is a value of a linear type (a function used at most once)}}
\;\textsf{(G-LinClosure, intended)}
$$

G-LinClosure is the rule [D-8.3] found missing: a partial application, or
a lambda, that captures a value of a linear type is itself to be used at
most once (or refused). The Rust compiler has it as call-once functions
(Chris, 2026-12-28): such a function is of a type of its own, a function
to be called at most once, which is linear and fits no type of a function
that may be called again; a lambda that captures a one-shot resumption is
one too. IdyllBoot does not have it yet.

### 8.10.4 Threads and linearity

What crosses to another thread (a thread's starting function and what it
captures, a message sent, an answer, a request to a host) is copied, so it
is taken at ω (`send : {a : Type} -> (ch : [] Channel a) -> a -> ()`, where
`a` is taken at ω); by G-LinInst no linear value is ever sent (§9.14).

## 8.11 Literals at a type variable

A numeric literal checked against a rigid type variable `n` is read through
`n`'s `Integer` instance (`fromInt`; `Floating`'s `fromFloat` with a point),
found by the auto search of §11.7 (§11.16.2). The instance found is a *use* of the auto
binder that provides it, and is charged at the grade the method takes its
dictionary at (ω for `fromInt`): an auto binder used by a literal must
allow ω.

**Example.** `zero : {n : Type} -> {auto d : [0] Integer n} -> n` with
`zero = 0` is refused: `d` has grade `0`, but is used ω times.

## Sources

- `compiler/idyllic-typecheck/src/grade.rs` (the algebra, defaults,
  `join`, `at_least_once`, `fits`), `value.rs` (`Poly`, normal form, `join`),
  `eval.rs:792-870` (`to_poly`, `renormalise`, `grade_range`),
  `elab.rs` (`binder_grades`, `written_grades`, `leave_key_of`,
  `fits_or_waits`, `settle_grade`, `grade_fits`, `join_usage`,
  `leave_groups`, `apply_to`, `unbox`, `default_grade`, G-Pi in `infer`,
  `linear_fields`, `shared_fields`, grade literals at `elab.rs:3035-3060`),
  `matching.rs:300-352, 1560-1600` (`slot_grade`, `split_use`, the matched
  value's grade), `linear.rs` (all of §8.10), `unify.rs:31-110` (G-SubPi,
  covariance), `lib.rs:157-290` (`Usage`: `scale`, `join`, `+`).
- `IdyllBoot/src/Grades.idl` (the algebra), `IdyllBoot/src/Elab.idl`
  (`settleGrade` 1346, `leaveKey` 1450-1480, `atLeastOnce` 3708,
  `isLinear`/`noteHeld`/`heldIn` 8410-8490, `LinearInstance` 8736,
  `LinearTopLevel` 8823, `LinearBox` 8870).
- `compiler/idyllic-parser/src/lib.rs` (grammar comment lines 20-70;
  `annotation`, `[]`, box atoms; `observing`).
- `TUTORIAL.md`: Grades, Ranges, Worked-out grades, Linear modules, Literals
  at a type variable, Linear types, Grades flow through calls, A term isn't
  charged for its types, Fields keep their grade, Boxes (all), Grade
  polymorphism, Working out grades, Grades in types, What's missing.
- `README.md` Known gaps; `lib/Std/src/Collections/Mut/Array.idl`,
  `lib/Std/src/Thread.idl`.
- Audit notes (verified against this branch): TC-1, TC-3, TC-5, TC-6, TC-8
  are refused here; TC-4 is still accepted ([D-8.3]).
