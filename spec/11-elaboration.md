# 11. Elaboration

**Status: draft.** This chapter says how every form of the surface language
(§4) means a term of Core (§6): the meaning of a surface program is the
meaning of the Core it elaborates to, typed by §7–§10 and run as §12 says.

## 11.1 Scope

### 11.1.1 What elaboration is

Elaboration takes a renamed program (§5) and produces, for each definition
and for the program's expression, a closed Core term together with its type.
It does four things at once:

1. it **checks** the program against the typing rules of §7–§10, refusing it
   where no Core term could be well typed;
2. it **fills in** what the program leaves out: implicit arguments
   (§11.5), auto arguments (§11.7), the types of unannotated binders, holes
   `_` (§11.19), the instance a trait method is called at, the meaning of an
   overloaded name (§11.17), the type a numeric literal is read at
   (§11.16), the constructors a sequence literal is built with (§11.15);
3. it **translates** the surface forms that Core does not have: traits and
   instances (§11.8), records (§11.9), tuples (§11.10), copatterns (§11.11),
   equations, guards, `where` and `with` (§11.12–§11.14), operators and the
   other derived forms of §11.3;
4. it **records** what later stages need: which arguments are erased
   (grade `0`), the type of each binder, where each term was written.

### 11.1.2 Stages

Elaboration happens in two stages, and this chapter specifies both.

* **Derived forms** (§11.3) are purely syntactic: a surface form is replaced
  by another surface form before names are resolved, without looking at a
  type. `if c then a else b` is a `case` on `c`; `a + b` is `(+) a b`;
  `(a, b, c)` is `Pair a (Pair b c)`. Each is written `e ↦ e′`.
* **Type-directed elaboration** (§11.4 onward) works on the renamed term,
  bidirectionally (§11.2.4), producing Core.

Macros (§13) run before both: a macro call is replaced by what it writes,
and that is elaborated as written. Derives (§13) are the same: what a
`@derive` writes is added to the module before renaming. This chapter says
nothing more about either.

### 11.1.3 Conformance

A conforming implementation **must** accept a program exactly when this
chapter, with §7–§10, gives every definition and the program's expression an
elaboration, and every metavariable a solution (§11.6.6). For an accepted
program it **must** compute what the Core given here computes (§12).

An implementation **may** elaborate a form to a different Core term than the
rules show, provided the two are convertible (§7, `Γ ⊢ M ≡ N`) at the same
type, have the same erasure (the same subterms at grade `0`), and the same
effects (§9). Names the rules invent (`#section@…`, `#match@…`, `#super0`)
are not observable and are fixed here only for definiteness.

Diagnostics' wording is not specified. Where this chapter says a program is
*refused*, an implementation must report an error; where it says something
is *reported* as a warning, an implementation should, and must still accept.

## 11.2 Notation and judgments

### 11.2.1 Terms

Surface terms, after renaming, are written `e`, `f`, `a`; patterns `p`, `q`;
types written by the programmer `T`, `U` (they are terms). §4 gives their
grammar. The renamed forms this chapter cases on are those of the HIR
(compiler/idyllic-hir): variables `x` (each resolved to one binding, or to
several for an overloaded name, §11.17), `Type`, literals, `(x : [g] T) → U`
with plicity explicit, implicit `{x : T} → U` or auto `{auto x : T} → U`,
`\x → e`, `e a`, `e {a}`, `e @{a}`, `e : T`, `_`, `?n`, `[e]`, `∞`, `r..s`,
`let [x] = e in e′`, `let` with bind groups, `case e of` clauses, equations
(written `match{cls}`, the equations of one definition with its name
dropped), `T ! ε`, rows, `handle`, sequence nil/cons, array literals, and
record updates. Two forms are never written but made by earlier stages: the
*search term* `⟨search⟩` (§11.7.6) and the *omitted type* `⟨omitted⟩`, a type
left to unification without a report (§11.5.4).

Core terms are written `M`, `N`, types `A`, `B`, in the notation of §6.3
(types are Core terms). This chapter uses its forms, with three
abbreviations of its own:

```
M ::= x | κ | ?α | Type ℓ | literal | primitive
    | (x :^{r,q}_π A) → B          -- π ∈ {ex, im, au}: §6's explicit, implicit, auto
    | λx. M | M N | let x = M in N
    | case M of {alts} | cocase {d → M ; …} | M.d
    | [M] | unbox M | A [r] | B ! ε
    | erased(M)                     -- ⟨Erased⟩ M: an argument never computed
    | goal⟨n⟩                       -- ⟨Goal(n)⟩ ⊥err: a goal left for later
    | Error                         -- ⊥err: what an ill-typed term elaborates to
```

`κ` ranges over constants (§6.3.5): data types, constructors, codata types,
destructors `d`, effects, operations, natives and recursive definitions,
each declared once with its type in the signature (§6.7). `?α` is §6's
metavariable `?m`. A Core application does not record plicity: `M N`
applies whatever binder `M`'s type has next (§6.3.6). Where `q`, the
second grade, is the default it is not written.

**Erasure of an argument.** For a binder of grade `r`, the argument as it is
put into Core is

$$\lceil N \rceil_r = \begin{cases} \mathsf{erased}(N) & \text{if } r = 0\\ N & \text{otherwise}\end{cases}$$

(`Checker::argument`). Every rule below that applies a function to an
argument for a binder of grade `r` uses `⌈N⌉_r`; the rules write `M N` for
short.

### 11.2.2 Elaboration contexts

An elaboration context extends the typing context of §7:

```
Γ ::= ·
    | Γ, x :^{r} A            -- a variable, with its grade (§8)
    | Γ, x :^{r}_{auto} A     -- a variable that a search may find (§11.7)
    | Γ, x := M : A           -- a variable defined as M (matching, §11.12)
```

An `auto`-marked variable is an ordinary variable for typing; the mark only
makes it a candidate for search. A binder is marked when it is an auto
binder (`{auto x : A}`, `C a =>`), and also when it is a trait record's
superclass field or the `self` of a trait method (§11.8), so that a search
inside the rest of a type can find it (`elab.rs`, the `dictionary` case of
`TermKind::Pi`). `x := M : A` makes `x` convertible with `M` (§7).

The global signature, the constants and their types, is part of `Γ` and not
written.

### 11.2.3 Metavariables

A **metavariable** `?α` stands for a term not yet known. The metavariable
context `Σ` holds, for each, the context it was made in and its type, and,
once solved, its solution:

```
Σ ::= · | Σ, ?α : (Γ ⊢ A) | Σ, ?α := M : (Γ ⊢ A)
```

A metavariable is made **closed and applied**: a fresh metavariable in
context `Γ = x₁ …, xₙ` is the Core term `?α x₁ … xₙ` with `?α` of the closed
type `(x₁ : A₁) → … → (xₙ : Aₙ) → A`. So it never captures, and solving it
abstracts over the variables it may mention (§11.6.2). Writing
`fresh(Γ, A)` for this term, every rule that makes one extends `Σ`.

Some metavariables are **placeholders**: they stand for a search not yet
made (§11.7.5), a literal not yet read (§11.16.3), or an overloaded term not
yet chosen (§11.17). A placeholder is solved by its search, its reading or
its choice, and is otherwise like any metavariable: unification that meets
it may solve it (§11.7.5).

Every judgment below threads `Σ`: it takes one and gives back an extension
of it. The rules leave `Σ` out; a premise that solves or makes a
metavariable extends it for the premises after it, left to right.

### 11.2.4 Judgments

**Synthesis.** `Γ ⊢ e ⇝ M ⇒ A` — in `Γ`, the surface term `e` elaborates to
the Core term `M`, whose type is synthesised as `A`.

**Checking.** `Γ ⊢ e ⇝ M ⇐ A` — in `Γ`, `e` elaborates to `M` of the given
type `A`. `A` is an input and is weak-head normalised (forced, §7) before
any rule is chosen.

**Types.** `Γ ⊢ T ⇝ A type_ℓ` — `T` elaborates to a type `A` in
`Type_ℓ`; it is `Γ ⊢ T ⇝ A ⇒ B` with `B` forced to `Type_ℓ` (`infer_type`),
and the term's effects must be empty and its usage is dropped (a term is not
charged for its types, §8). `Γ ⊢ T ⇝ A type` hides `ℓ`.

**Effects.** A Core term has, besides its type, the row `ε` of effects that
computing it may perform (§9). The elaboration judgments do not show it:
`M`'s row is the one §9 gives `M`. Where a rule constrains it, the rule
says so, writing `Γ ⊢ e ⇝ M ⇒ A ! ε`.

**Grades.** How often `M` uses each variable is what §8 says of `M`; the
elaborator computes it as it goes (`Usage`), but it is a function of the
Core and is not restated here. Elaboration makes grade metavariables of its
own in three places, each specified where it is made: a box's grade
(§11.4.8), an unannotated parameter's grade (§11.5.5), and the join of two
alternatives' usages (§11.12.6).

**Insertion.** `Γ ⊢ M : A ▷ M′ : A′` — applying `M : A` to what its type
asks for and the program did not write (§11.5.1, §11.7.2). `▷ᵢ` inserts only
implicit arguments, `▷ₐ` only auto ones, `▷` both.

**Unification.** `Γ ⊢ A ≐ B` — `A` and `B` are made convertible, solving
metavariables (§11.6). **Subsumption.** `Γ ⊢ A ≼ B` — a term of type `A`
may be used where `B` is wanted: §7's subtyping (cumulativity, grades that
fit, rows that are smaller, covariant data parameters), deciding it with
`≐` where it compares terms (`Checker::subtype`).

**Search.** `Γ ⊢ search(A) ⇝ M` — the search for an auto argument of type
`A` finds `M` (§11.7).

**Matching.** `Γ ⊢ P ⇝ M ⇐ A` — the match problem `P` (§11.12.2), against
the goal `A`, elaborates to the case tree `M`.

**Derived forms.** `e ↦ e′` — a syntactic rewriting (§11.3), applied
everywhere, innermost first, before renaming.

### 11.2.5 Soundness

Every rule below is to satisfy: if `Γ ⊢ e ⇝ M ⇐ A` (or `⇒ A`) and, at the
end of the enclosing definition, every metavariable in `M` and `A` is
solved, then `Γ ⊢ M : A ! ε` by §7–§10 for the `ε` the context allows, once
each metavariable is replaced by its solution. A conforming implementation
must not accept a program whose elaborated Core is not well typed.

**Note.** The Rust compiler checks grades and effects during elaboration
rather than on the finished Core; the statement above is what that is to
agree with.

### 11.2.6 Order

A module is elaborated in this order (`check_module_as` in
`compiler/idyllic-typecheck/src/lib.rs`):

1. data types, codata types and effects, each group of mutually mentioning
   ones together (§7);
2. the bind groups of the module's definitions, in the dependency order the
   SCC pass of §5 gives (each group a single definition or a strongly
   connected set of them), a data type being declared before the first group
   that mentions it;
3. the program's expression, if the root module has one (§11.18.4), and
   `main` (§11.18.5).

Each definition is elaborated on its own: its signature (§11.5.4), then its
right-hand side against it, then the **settling** of what it left
(§11.6.6). Nothing a definition leaves unsolved may be solved by a later
definition. A hint (§11.7) is checked before any definition that may want
it (`note_ahead`), which the dependency order gives, since a search names
the hint it finds.

## 11.3 Derived forms

Each rule of this section rewrites a surface form, before renaming and
without types. The names the rewriting introduces (`#section@k`,
`#match@k`, `#_@k`, `#instance@k`, with `k` where the form is written) are
names no program can write, so they capture nothing.

### 11.3.1 Conditionals and the Boolean operators

$$
\dfrac{}{\texttt{if}\ c\ \texttt{then}\ a\ \texttt{else}\ b \;\mapsto\; \texttt{case}\ c\ \texttt{of}\ \{\texttt{True} \to a;\ \texttt{False} \to b\}}
\;\textsf{(El-D-If)}
$$

$$
\dfrac{}{a\ \texttt{and}\ b \;\mapsto\; \texttt{case}\ a\ \texttt{of}\ \{\texttt{True} \to b;\ \texttt{False} \to \texttt{False}\}}
\;\textsf{(El-D-And)}
\qquad
\dfrac{}{a\ \texttt{or}\ b \;\mapsto\; \texttt{case}\ a\ \texttt{of}\ \{\texttt{True} \to \texttt{True};\ \texttt{False} \to b\}}
\;\textsf{(El-D-Or)}
$$

`True` and `False` here are the Boolean literals, whatever names are in
scope. So `and` and `or` evaluate `b` only when they have to, and `b`'s
effects happen only then (§12). `and` and `or` are keywords; they are not
functions and cannot be passed, but they can be sectioned (§11.3.3), which
makes a lambda around the `case`.

### 11.3.2 Operators and fixity

An operator chain `e₀ op₁ e₁ … opₙ eₙ` (§4) is grouped by the operators'
fixities, and then each operator application is rewritten:

$$
\dfrac{op \notin \{\texttt{and}, \texttt{or}\}}{a\ op\ b \;\mapsto\; (op)\ a\ b}
\;\textsf{(El-D-Op)}
\qquad
\dfrac{}{a\ \texttt{`}f\texttt{`}\ b \;\mapsto\; f\ a\ b}
\;\textsf{(El-D-Backtick)}
$$

`(op)` is the variable whose name is the operator; what it means is decided
by renaming (§5) like any name, and may be overloaded (§11.17). Nothing after
this section knows about infix syntax.

**Fixity and grouping** are §4.9's: the language's own fixities (Table
4.9.1: `*` `/` `%` `infixl 7`, `+` `-` `infixl 6`, `::` `++` `infixr 5`, the
comparisons `infix 4`, `and` `infixr 3`, `or` `infixr 2`, `|>` `infixl 1`,
`<|` `infixr 0`, `>>` `infixl 9`, `<<` `infixr 9`), declarations (`infixl 6 <+>`), the default `infixl 9`
(for a name in backticks too), and precedence climbing, which refuses two
adjacent operators of one level that are both `infix` or that group
differently. This section takes the grouped chain and rewrites each
operator application by El-D-Op and El-D-Backtick, innermost first.

**Example.** `1 <+> 2 * 3` with `infixl 6 <+>` is `(<+>) 1 ((*) 2 3)`;
`a == b == c` is refused.

`..` (a grade range) and `:?` (which ends an interpolation hole) are not
operators in a chain. `-` immediately before a numeric literal that does not
follow an operand is part of the literal (§2), so `f -1` is `f (-1)` and
`(- 1)` is a section.

### 11.3.3 Sections

$$
\dfrac{x = \#\texttt{section@}k}{(op\ e) \;\mapsto\; \lambda x.\ x\ op\ e}
\;\textsf{(El-D-SectR)}
\qquad
\dfrac{x = \#\texttt{section@}k}{(e\ op) \;\mapsto\; \lambda x.\ e\ op\ x}
\;\textsf{(El-D-SectL)}
$$

The operand of a section is everything on its side of the operator inside
the parentheses, so `(* 2 + 3)` is `\x → x * (2 + 3)`: the body `x op e` is
then grouped by El-D-Op as written, with `e` already a whole term. `op` may
be any chain operator, a name in backticks, `and` or `or`. A section of a
tuple, `(a, b +)`, is refused.

### 11.3.4 Pipes and composition

`x |> f` and `f <| x` are ordinary applications of the prelude's `(|>)` and
`(<|)` (`lib/Std/src/Function.idl`), whose types are

```idris
(|>) : {a b : Type} -> {r : Grade} -> (x : [r] a) -> ((y : [r] a) -> b ! e) -> b ! e
(<|) : {a b : Type} -> {r : Grade} -> ((y : [r] a) -> b ! e) -> (x : [r] a) -> b ! e
```

so the argument is passed at whatever grade `f` takes it, and the call has
`f`'s effects.

`f >> g` ("`f`, then `g`") and `g << f` are likewise ordinary applications
of the prelude's `(>>)` and `(<<)`, in the same module:

```idris
(>>) : {a b c : Type} -> (a -> b ! e) -> (b -> c ! e) -> a -> c ! e
f >> g = \x -> g (f x)

(<<) : {a b c : Type} -> (b -> c ! e) -> (a -> b ! e) -> a -> c ! e
g << f = \x -> g (f x)
```

Both are the function that a pipe through `f` and then `g` is, so
`\x -> x |> f |> g` and `f >> g` compute the same for every `x`. Unlike the
pipes they take no grade: the functions composed take their arguments
at ω (`Std.Function` is not linear, §8.4.2), and both share one effect row `e`, which the composed
function has when it is called. None of the four is a derived form; they
are in this chapter because their fixities are the language's (§4.9.1).

**Note.** `docs/STYLE.md` prefers the point-free form in a small function
(`vertices = size >> below >> arrayToList` over
`vertices g = g |> size |> below |> arrayToList`) and keeps the pipe where a
name makes the chain clearer or is needed anyway. That is a rule of style:
the two forms mean the same.

### 11.3.5 Tuples and constraint lists

$$
\dfrac{n \ge 2}{(e_1, e_2, \ldots, e_n) \;\mapsto\; \texttt{Pair}\ e_1\ (e_2, \ldots, e_n)}
\;\textsf{(El-D-Tuple)}
\qquad
\dfrac{}{(e) \;\mapsto\; e}
\;\textsf{(El-D-Paren)}
$$

The same rewriting applies to tuple patterns and to tuple types. `Pair` is
the prelude's (`TUPLE` in `idyllic-ast`): the type where a type is written,
the constructor elsewhere, whatever else is in scope by that name. `()` is
the unit literal and the unit type (§11.10).

A constraint list before `=>` is not a tuple:

$$
\dfrac{}{(C_1, \ldots, C_n) \Rightarrow T \;\mapsto\; \{\texttt{auto}\ \_ : C_1\} \to \cdots \to \{\texttt{auto}\ \_ : C_n\} \to T}
\;\textsf{(El-D-Constraints)}
$$

and a single `C => T` is `{auto _ : C} → T`. So `(C a, D b) => t` and
`C a => D b => t` are the same type. An auto argument whose type is a tuple
must be written `{auto p : (a, b)}`.

### 11.3.6 String interpolation

A string with holes `"s₀${e₁}s₁…${eₙ}sₙ"`, each hole `e` or `e:?`
(§2), is rewritten to a right-nested concatenation of its non-empty pieces
and rendered holes:

$$
\dfrac{\mathit{parts} = [\,s_0, \rho(h_1), s_1, \ldots, \rho(h_n), s_n\,] \setminus \{\texttt{""}\}}
      {\texttt{"}s_0\texttt{\$\{}h_1\texttt{\}}\cdots s_n\texttt{"} \;\mapsto\; p_1\ \texttt{++}_{\mathrm{str}}\ (p_2\ \texttt{++}_{\mathrm{str}}\ (\cdots\ p_m))}
\;\textsf{(El-D-Interp)}
$$

where `ρ(e) = display e` and `ρ(e:?) = debug e`. `display` and `debug` are
the prelude's (the `Display` and `Debug` methods), and `++_str` is the
string-append primitive, whatever those names mean where the string is
written (`#display`, `#debug`, `#append` in the renamer). An interpolation
with no non-empty piece is never formed, since it has at least one hole.

### 11.3.7 Binders that take a value apart

A lambda's parameter, a `let` line and a `where` line may be a pattern in
parentheses, or a record pattern, rather than a name (§4):

$$
\dfrac{p\ \text{not a name}\qquad x = \#\texttt{match@}k}{\lambda p.\ e \;\mapsto\; \lambda x.\ \texttt{case}\ x\ \texttt{of}\ \{p \to e\}}
\;\textsf{(El-D-LamPat)}
$$

A lambda with several parameters is curried first: `\p q → e` is
`\p → \q → e`. A lambda any of whose parameters is an implicit pattern
`{p}` or `@{p}` is instead one equation (§11.12), `match{(p q …) = e}`.

A `let` block's lines are a list of declarations and pattern lines
`p (: T)? = e`. A pattern line splits the block (`let_lines`):

$$
\dfrac{}{\texttt{let}\ ds_1;\ p = e;\ ls\ \texttt{in}\ b \;\mapsto\; \texttt{let}\ ds_1\ \texttt{in}\ \texttt{case}\ e\ \texttt{of}\ \{p \to \texttt{let}\ ls\ \texttt{in}\ b\}}
\;\textsf{(El-D-LetPat)}
$$

where `ds₁` are the declarations before it (one bind group, §11.18.1), and
`p : T = e` is `p = (e : T)`. So the lines before a pattern line do not see
what it binds, and the lines after do. A `let` with no declarations left
around a part is no `let`.

A pattern that can fail to match is refused as a `case` that does not cover
its scrutinee is (§11.12.7): `let (Just x) = e` is "missing: Nothing".

$$
\dfrac{x = \#\texttt{\_@}k}{\texttt{let}\ \_ = e;\ ls\ \texttt{in}\ b \;\mapsto\; \texttt{let}\ x = e;\ ls\ \texttt{in}\ b}
\;\textsf{(El-D-LetWild)}
$$

`_ = e` binds a name nothing can mention, so `e` is computed for its effects
(in the block's order, §12) and its value dropped. Two such lines are two
bindings.

### 11.3.8 Guards and `where`

An equation's right-hand side `rhs where ls` (§4) attaches the `where`
block's lines `ls` to its parts (`with_where`). Let `wrap(e)` be
`let ls in e` (with El-D-LetPat for its pattern lines). Then:

* `= e where ls` is `= wrap(e)`;
* guards whose last guard **always holds** — the literal `True`, or the name
  `otherwise` when the `where` block does not bind `otherwise` — are an `if`
  chain with the `where` around it once:

$$
\dfrac{g_n \in \{\texttt{True}, \texttt{otherwise}\}}
{\mid g_1 = e_1 \cdots \mid g_n = e_n\ \texttt{where}\ ls \;\mapsto\;
 \mid g_n = \mathit{wrap}(\texttt{if}\ g_1\ \texttt{then}\ e_1\ \texttt{else} \cdots \texttt{if}\ g_{n-1}\ \texttt{then}\ e_{n-1}\ \texttt{else}\ e_n)}
\;\textsf{(El-D-GuardsWhere)}
$$

  when `gₙ` is a name; when it is the literal `True`, the right-hand side is
  the plain `= wrap(if … else eₙ)`. The guard `otherwise` is kept around the
  chain because the parser cannot tell that it is the prelude's: where it is
  the prelude's it is seen to hold (§11.12.5), and where it is a local
  variable that is `False`, the next equation is tried. So a value the
  `where` binds is computed once, before the first guard.

* other guards each get the `where` around the guard and around its result:

$$
\dfrac{g_n \notin \{\texttt{True}, \texttt{otherwise}\}}
{\mid g_1 = e_1 \cdots \mid g_n = e_n\ \texttt{where}\ ls \;\mapsto\;
 \mid \mathit{wrap}(g_1) = \mathit{wrap}(e_1) \cdots \mid \mathit{wrap}(g_n) = \mathit{wrap}(e_n)}
\;\textsf{(El-D-GuardsEach)}
$$

  (a guard `True` or `otherwise` among them is left unwrapped when the block
  has a pattern line, so that it is still seen to hold). So a value is
  computed again in each guard tried.

* `impossible` takes no `where`; a `with` right-hand side's equations have
  `where`s of their own.

**Note.** The two readings differ only in how often a `where` value is
computed and, for an effectful one, how often its effects happen; this is
the intended meaning (TUTORIAL.md, *`where`*; docs/STYLE.md).

### 11.3.9 Equations of one definition

The renamer pairs a signature with its equations (§5) and makes the
definition's right-hand side (`Bind`):

* one equation whose patterns are all names (possibly annotated, or `[y]`)
  or `_`, with a plain right-hand side: the lambda `\x₁ … xₙ → e`, where an
  unboxing pattern `[y]` becomes a parameter `b` and `let [y] = b in …`
  around the body, `_` a parameter named `_`, and a result type written
  inline, `f x : U = e`, the annotation `(e : U)`;
* any other equations: `match{cls}` (§11.12), the clauses being the
  equations with the name left off. All must have the same number of
  explicit patterns (§11.12.2).

An operator defined infix, `Z + m = m`, is an equation of `(+)` with two
patterns; one defined in backticks, `` a `plus` b = … ``, of `plus`. A
copattern equation `(f p).D q = e` is an equation of `f` with the patterns
`p .D q` (§11.11.3).

### 11.3.10 Signatures: unbound names

A signature binds, in front of it, each lower-case name it mentions that
nothing binds, as an implicit argument whose type is left to unification,
in order of first appearance (`signature` in the renamer):

$$
\dfrac{a_1, \ldots, a_n\ \text{the free lower-case names of}\ T,\ \text{in order}}
{f : T \;\mapsto\; f : \{a_1 : \langle\mathit{omitted}\rangle\} \to \cdots \to \{a_n : \langle\mathit{omitted}\rangle\} \to T}
\;\textsf{(El-D-SigBind)}
$$

What `⟨omitted⟩` comes to, and what else a signature leaves open, is
§11.5.4's.

### 11.3.11 Records, traits and instances

`record`, `trait` and `instance` declarations are rewritten into data
types, signatures and definitions by the parser and renamer; §11.8 and
§11.9 give those rewritings, as they are best read beside what they mean.

## 11.4 The bidirectional core

### 11.4.1 Discipline

Every renamed term is elaborated in one of two modes. A term that
**describes itself** — a variable, a literal read at its default, an
annotation, an application, a function type, `Type` — synthesises its type
(`infer`). A term that **needs to be told** its type — a lambda, a box, an
implicit function, a `case`, equations, a sequence or array literal, a hole,
a goal, a numeric literal at a non-default type — is checked against one
(`check`). The two meet in two places:

* **mode switch** (El-Sub, §11.4.10): a term checked against a type, for
  which no checking rule applies, is synthesised, its pending implicit and
  auto arguments inserted, and its type subsumed by the one wanted;
* **synthesis of what wants checking**: a lambda, box, hole, goal, `case`,
  equations or sequence with nothing to check against synthesises by making
  metavariables for what it would have been told (El-Lam-Inf, El-Box-Inf,
  El-Hole-Inf, …).

So any term can be elaborated in either mode. Annotations `(e : T)` are how
a program moves a term from synthesis to checking.

### 11.4.2 Variables and constants

$$
\dfrac{x :^{r} A \in \Gamma \ \text{(or}\ x :^{r}_{\mathit{auto}} A,\ x := M : A)}{\Gamma \vdash x \leadsto x \Rightarrow A}
\;\textsf{(El-Var)}
\qquad
\dfrac{\kappa : A \ \text{declared}}{\Gamma \vdash \kappa \leadsto \kappa \Rightarrow A}
\;\textsf{(El-Const)}
$$

A top-level definition whose computation has effects (§9: a non-recursive
top-level `x = e` with `e : A ! ε`) synthesises `A`, and a use of it has the
effects `ε` too. A name the renamer could not resolve has already been
refused and elaborates to `Error` quietly. A name with several meanings is
§11.17's.

### 11.4.3 Annotation

$$
\dfrac{\Gamma \vdash T \leadsto A\ \mathsf{type} \qquad \Gamma \vdash e \leadsto M \Leftarrow A}
      {\Gamma \vdash (e : T) \leadsto M \Rightarrow A}
\;\textsf{(El-Ann)}
$$

The annotation leaves no trace in Core.

### 11.4.4 Universes

$$
\dfrac{}{\Gamma \vdash \texttt{Type} \leadsto \mathsf{Type}_0 \Rightarrow \mathsf{Type}_1}
\;\textsf{(El-Type)}
\qquad
\dfrac{n\ \text{an integer literal},\ 0 \le n < \ell_{\max}}{\Gamma \vdash \texttt{Type}\ n \leadsto \mathsf{Type}_n \Rightarrow \mathsf{Type}_{n+1}}
\;\textsf{(El-TypeN)}
$$

`Type n` with `n` anything but an integer literal is refused ("a universe level is a
number"). `Type [r]` is the modality on `Type` (El-Modality), not a level.
Cumulativity (`Type_m ≼ Type_n` for `m ≤ n`) is §7's and enters through
`≼`.

### 11.4.5 Function types

$$
\dfrac{\Gamma \vdash T \leadsto A\ \mathsf{type}_{\ell_1} \qquad
       r = \mathit{grade}_\pi(g, A) \qquad
       \Gamma, x :^{r}_{[\pi = \mathit{au}]} A \vdash U \leadsto B\ \mathsf{type}_{\ell_2}}
      {\Gamma \vdash (x : [g]\ T)_\pi \to U \leadsto (x :^{r}_\pi A) \to B \Rightarrow \mathsf{Type}_{\max(\ell_1, \ell_2)}}
\;\textsf{(El-Pi)}
$$

`π` is the binder's plicity; a plain arrow `T → U` is the same with a name
nothing mentions. If `U` is `U′ ! ε`, `B` is `B′ ! ε` with `ε` elaborated as a
row (§9). The second grade `(x : (s, r) T)`, how often the rest of the type
may mention `x`, is checked against `B` as §8 says. The binder is marked
`auto` in the codomain's context when `π = au`, and also when `x` is a
trait record's superclass field or `self` (§11.2.2).

**Default grades.** When the binder writes no grade, `grade_π(·, A)` is
§8.4.2's (`TermKind::Pi` in `elab.rs`):

| Binder | Grade with none written |
| --- | --- |
| implicit `{x : T}` | `0` (erased) |
| auto `{auto x : T}`, `C ⇒` | `ω` (`[]`) |
| explicit, `A` a linear type (§8) | `1` |
| explicit, one of a definition's own parameters in its signature, outside a `@linear` module | a grade metavariable, settled from the body (§11.5.5) |
| explicit, otherwise | the module's default: `1` in a `@linear` module, `ω` elsewhere (§8) |

A constructor's own fields, the value a destructor observes and the value a
projection reads have defaults of their own (§8.4.2 rules 4–5; §11.9.1,
§11.11.1).

A binder whose domain is `⟨omitted⟩` (§11.3.10) gets `fresh(Γ, Type_?)` as
its type, in whatever universe unification finds.

### 11.4.6 Lambdas

$$
\dfrac{(\Gamma \vdash T \leadsto A'\ \mathsf{type} \quad \Gamma \vdash A' \doteq A)_{\text{if}\ T\ \text{written}} \qquad
       r = \mathit{written}(g, r_\Pi) \qquad
       \Gamma, x :^{r} A \vdash e \leadsto M \Leftarrow B ! \varepsilon_B}
      {\Gamma \vdash \lambda (x : [g]\ T).\, e \leadsto \lambda x.\, M \Leftarrow (x :^{r_\Pi}_{\mathit{ex}} A) \to B ! \varepsilon_B}
\;\textsf{(El-Lam-Chk)}
$$

The binder takes its type and grade from the function type wanted. A type
written on the binder, `\(x : T) → e`, is elaborated and unified with `A`
(`written_type`); a grade written on it must be the one wanted, or fit
inside it (`written_grades`, §8). The body is checked against the codomain,
and its effects must be among the codomain's row `ε_B` (§9). A lambda
written with a second grade `(x : (s, r) T)` is refused: only a function
type may say it.

$$
\dfrac{A = \begin{cases} A_T & \text{if}\ \Gamma \vdash T \leadsto A_T\ \mathsf{type}\\ \mathit{fresh}(\Gamma, \mathsf{Type}_?) & \text{if no type is written}\end{cases}
       \qquad r = \mathit{grade}(g)
       \qquad \Gamma, x :^{r} A \vdash e \leadsto M \Rightarrow B ! \varepsilon}
      {\Gamma \vdash \lambda x.\, e \leadsto \lambda x.\, M \Rightarrow (x :^{r}_{\mathit{ex}} A) \to B ! \varepsilon}
\;\textsf{(El-Lam-Inf)}
$$

`r` is the written grade, else the module's default, else — for a parameter
of a definition with no signature — a grade metavariable settled from the
body (§11.5.5). There is no generalisation: `\x → x` alone leaves its
binder's type unsolved and is refused (§11.6.6).

### 11.4.7 Application

$$
\dfrac{\Gamma \vdash f \leadsto F \Rightarrow A_f \qquad
       \Gamma \vdash F : A_f \rhd F' : (x :^{r}_{\mathit{ex}} A) \to B ! \varepsilon \qquad
       \Gamma \vdash a \leadsto N \Leftarrow A \qquad
       \Gamma \vdash F'\,\lceil N\rceil_r : B[N/x] \rhd_a M : C}
      {\Gamma \vdash f\ a \leadsto M \Rightarrow C}
\;\textsf{(El-App)}
$$

The function is synthesised; the implicit and auto arguments its type
starts with are inserted (§11.5.1, §11.7.2); the argument is checked against
the domain; then the auto arguments the result type starts with are
inserted (`insert_autos`), but not its implicit ones, which wait for the
next argument or for El-Sub. The call has the effects `ε` (§9). The
argument's value is substituted into `B` only where `B` depends on `x` (or
`A` is a universe); an argument that `B` depends on, or whose grade is `0`,
must be pure, else the program is refused ("impure argument", §9).

If the function is a `Thunk`, it is forced first (§10). If `A_f`, after
insertion, is an unsolved metavariable:

$$
\dfrac{\Gamma \vdash f \leadsto F \Rightarrow \,?\alpha\,\bar{x} \qquad
       A = \mathit{fresh}(\Gamma, \mathsf{Type}_?) \quad
       B = \mathit{fresh}((\Gamma, y : A), \mathsf{Type}_?) \quad
       \varepsilon = \mathit{fresh}(\Gamma, \mathsf{Row}) \qquad
       \Gamma \vdash ?\alpha\,\bar{x} \doteq (y :^{\omega}_{\mathit{ex}} A) \to B ! \varepsilon \qquad \cdots}
      {\Gamma \vdash f\ a \leadsto M \Rightarrow C}
\;\textsf{(El-App-Flex)}
$$

and El-App goes on with that function type. The row `ε` does not depend on
the argument; the result type `B` may. So `(\f → f 2) (\(n : Int) → n * 2)`
is `4`, but `\f → f 2 + f 1` alone is refused: `f`'s result type is a
metavariable applied to the argument, which nothing solves, and the search
for `+`'s `Add` instance waits on it to the end ("cannot tell what to look
for"). Otherwise, a function whose type is not a function type is
refused ("not a function").

**The modality.** Brackets juxtaposed to a type are a grade, not an
argument (`a [r]`, §8):

$$
\dfrac{\Gamma \vdash f \leadsto A \Rightarrow \mathsf{Type}_\ell \qquad \Gamma \vdash g \leadsto r \Leftarrow \mathsf{Grade}}
      {\Gamma \vdash f\ [g] \leadsto A\,[r] \Rightarrow \mathsf{Type}_\ell}
\;\textsf{(El-Modality)}
$$

and also when `f`'s type is an unsolved metavariable that unifies with
`Type_0`. `() [r]` is the unit type boxed.

### 11.4.8 Boxes

$$
\dfrac{\Gamma \vdash e \leadsto M \Leftarrow A}{\Gamma \vdash [e] \leadsto [\lceil M\rceil_r] \Leftarrow A\,[r]}
\;\textsf{(El-Box-Chk)}
\qquad
\dfrac{r = \mathit{fresh}(\Gamma, \mathsf{Grade}) \qquad \Gamma \vdash e \leadsto M \Rightarrow A_0 \qquad \Gamma \vdash M : A_0 \rhd M' : A}
      {\Gamma \vdash [e] \leadsto [M'] \Rightarrow A\,[r]}
\;\textsf{(El-Box-Inf)}
$$

What goes in a box is a value: its implicit and auto arguments are
inserted. A box of grade `0` is never opened, so its contents must be pure.
A linear value may not be boxed (§8).

$$
\dfrac{\Gamma \vdash e \leadsto M \Rightarrow A\,[r] \qquad \Gamma, x :^{r} A \vdash b \leadsto N \Leftarrow B}
      {\Gamma \vdash \texttt{let}\ [x] = e\ \texttt{in}\ b \leadsto \texttt{let}\ x = \mathsf{unbox}\ M\ \texttt{in}\ N \Leftarrow B}
\;\textsf{(El-LetBox)}
$$

and the same with `⇒`; then `B` may not mention `x` where `x` has no value
at type level (§7, `leave_type`). Where `e`'s type is not yet known to be a
box, it is unified with `?A [?r]`.

### 11.4.9 Grades as terms

Where `Grade` is wanted, numerals and `+`, `*` are grades (§8):

$$
\dfrac{n \ge 0}{\Gamma \vdash n \leadsto n \Leftarrow \mathsf{Grade}}
\;\textsf{(El-Grade-Num)}
\qquad
\dfrac{\Gamma \vdash a \leadsto r \Leftarrow \mathsf{Grade} \quad \Gamma \vdash b \leadsto s \Leftarrow \mathsf{Grade} \quad op \in \{+, *\}}
      {\Gamma \vdash a\ op\ b \leadsto r \mathbin{op_{\mathsf{G}}} s \Leftarrow \mathsf{Grade}}
\;\textsf{(El-Grade-Arith)}
$$

`op` here is the primitive or the prelude's trait method of that spelling,
not a program's own `+`. `∞` synthesises `Grade`; `r..s` checks both ends as
grades and is refused if it is empty. A negative numeral is refused.

### 11.4.10 The mode switch

$$
\dfrac{\text{no checking rule applies to}\ (e, A) \qquad
       \Gamma \vdash e \leadsto M \Rightarrow A_0 \qquad
       \Gamma \vdash M : A_0 \rhd M' : A_1 \qquad
       \Gamma \vdash A_1 \preccurlyeq A}
      {\Gamma \vdash e \leadsto M' \Leftarrow A}
\;\textsf{(El-Sub)}
$$

Two refinements:

* **An unknown type wanted.** If `A` is an unsolved metavariable applied to
  nothing, and `A₀` is small enough to solve it with (its universe is no
  larger than the one the metavariable must be in, `fits_meta`), no
  argument is inserted: `M′ = M` and `A₁ = A₀`. So `(\f → f) id` keeps `id`
  polymorphic, `: {a : Type} → a → a`, while `id id`, where the inner `id`
  would have to be in `Type`, has its implicit argument inserted, and is
  refused if nothing then says what it is ("could not infer the implicit
  argument a").

  $$
  \dfrac{\Gamma \vdash e \leadsto M \Rightarrow A_0 \qquad A = ?\alpha \qquad A_0 \ \text{fits}\ ?\alpha \qquad \Gamma \vdash A_0 \doteq ?\alpha}
        {\Gamma \vdash e \leadsto M \Leftarrow\, ?\alpha}
  \;\textsf{(El-Sub-Open)}
  $$

* **Thunks.** Where `A₁` and `A` differ by a `Thunk` (one is `Thunk B`
  and the other `B`, both known), `M′` is delayed or forced as §10 says
  before subsumption.

If subsumption fails but either side is *stuck on a metavariable* (§11.6.4),
the problem is postponed, not refused. If it fails otherwise, the program is
refused with a type mismatch, and `M′` is replaced by `Error` (an ill-typed
term is never evaluated, which keeps checking terminating: §7).

### 11.4.11 Implicit and auto functions wanted

When the type wanted is an implicit or auto function, and the term does not
itself bind that argument, the argument is bound around it, with no name:

$$
\dfrac{\pi \in \{\mathit{im}, \mathit{au}\} \qquad e\ \text{does not name it} \qquad
       \Gamma, \_ :^{r}_{[\pi = \mathit{au}]} A \vdash e \leadsto M \Leftarrow B}
      {\Gamma \vdash e \leadsto \lambda\_.\, M \Leftarrow (x :^{r}_{\pi} A) \to B}
\;\textsf{(El-ImpLam)}
$$

This rule is tried before every other checking rule. A term *names* the
argument when it is equations (or a lambda that is one, §11.3.7) whose first
equation's first pattern is an implicit pattern `{p}` (for an implicit
binder) or `@{p}` (for an auto one): then §11.12 binds it. The variable
bound has no name in the surface term, so it can only be inferred, or, when
auto, found by search (El-Search-Local).

**Example.** `id : {a : Type} → a → a; id x = x` checks `\x → x` against
`{a : Type} → a → a`: El-ImpLam binds `a`, El-Lam-Chk binds `x : a`.

## 11.5 Implicit arguments

### 11.5.1 Insertion

An implicit argument is filled with a fresh metavariable, for unification
to solve (`insert`, `insert_implicit`):

$$
\dfrac{N = \mathit{fresh}(\Gamma, A) \qquad \Gamma \vdash M\,\lceil N\rceil_r : B[N/x] \rhd M' : C}
      {\Gamma \vdash M : (x :^{r}_{\mathit{im}} A) \to B \rhd M' : C}
\;\textsf{(El-Ins-Imp)}
\qquad
\dfrac{A\ \text{not an implicit or auto function type}}{\Gamma \vdash M : A \rhd M : A}
\;\textsf{(El-Ins-Done)}
$$

Auto arguments are inserted by El-Ins-Auto (§11.7.2) in the same pass, in
the order the binders come. If `B` is `B′ ! ε`, the term `M′` has the
effects `ε` too (a function of no explicit arguments whose result has
effects, `{a : Type} → a ! Abort`, is called by inserting its argument).

`▷` is applied (§11.2.4): to a function before its explicit argument
(El-App); to a term synthesised for checking (El-Sub, unless El-Sub-Open);
to what goes in a box (El-Box-Inf). It is not applied after an
application's argument (only `▷ₐ` is) nor to a term synthesised in any
other position, so a synthesised term may have an implicit function type:
`let f = id in …` gives `f` the type `{a : Type} → a → a`.

### 11.5.2 An implicit argument given by hand

$$
\dfrac{\Gamma \vdash f \leadsto F \Rightarrow (x :^{r}_{\mathit{im}} A) \to B \qquad \Gamma \vdash a \leadsto N \Leftarrow A}
      {\Gamma \vdash f\ \{a\} \leadsto F\,\lceil N\rceil_r \Rightarrow B[N/x]}
\;\textsf{(El-ImpApp)}
$$

`f {a}` gives the implicit binder `f`'s type binds *next* (as Agda): `f` is
synthesised with nothing inserted, so `pair {Int} 1 True` gives `pair`'s
first implicit argument and leaves its second to El-Ins-Imp. If `f`'s type
does not begin with an implicit binder, the program is refused ("no
implicit argument is taken here"), except:

$$
\dfrac{\Gamma \vdash f \leadsto F \Rightarrow (x :^{r}_{\mathit{ex}} R) \to B \qquad R\ \text{is a row kind (§9)} \qquad \Gamma \vdash \{a\} \leadsto N \Leftarrow R}
      {\Gamma \vdash f\ \{a\} \leadsto F\,N \Rightarrow B[N/x]}
\;\textsf{(El-ImpApp-Row)}
$$

`Box {Fs}`, where `Box` takes an effect row explicitly: the braces are the
row of one effect, as after `!`.

### 11.5.3 Implicit patterns

In an equation (§11.12), the pattern `{p}` stands for the implicit argument
the type binds next, and `@{p}` for the auto one, matched against `p` like
any argument (`PatKind::Implicit`). Implicit arguments no pattern takes are
bound with no name, as El-ImpLam binds them; an equation that leaves out
`{p}` in one equation but gives it in another still lines up, since each
`{p}` is matched against the implicit binder it stands before. A pattern in
braces where the type has no implicit binder next is refused. A name bound
by `{n}` is still at the binder's grade: `{n : Nat}` is erased and its
value may not be returned unless the binder says `{n : [] Nat}` (§8).

### 11.5.4 Signatures

A definition's signature `f : T` is elaborated as a type, and then
**generalised** (`generalise` in `elab.rs`):

1. `T` is elaborated, `Γ ⊢ T ⇝ A type`, its `⟨omitted⟩` types (§11.3.10)
   becoming metavariables. What it put off (searches, literals, postponed
   problems, §11.6) is settled as far as it can be.
2. Each metavariable made while elaborating `T` that is still unsolved, and
   on which nothing from before the signature in the same definition has come
   to depend, is **bound in front of the signature** as an implicit, erased
   argument, `{a : K} →`, in this order: first those that are types (their
   kind the least universe their uses want, `Type` if nothing says), then
   those whose types mention only what is bound, each once what its own type
   mentions is (an index, a grade, a row). Each is replaced by its binder.
3. A metavariable still unsolved after that, that is not a row, is refused
   ("the signature does not say what … is"). A row left open is closed to
   the empty row.

So `sym : Eq x y → Eq y x` is `{a : Type} → {x : a} → {y : a} → Eq x y →
Eq y x`. A signature means what it says, whatever its body does: `f : P x →
Int` is `{a : Type} → {x : a} → P x → Int` even if the body only works for an
`Int`, and then the body is refused.

The right-hand side is then checked against the generalised type `A`
(`check_against_sig`). The implicit and auto binders the signature begins
with, as written, are bound **by their names**, so the right-hand side may
mention them (§5 puts them in its scope), and an auto one is marked for
search:

$$
\dfrac{\pi \in \{\mathit{im}, \mathit{au}\} \qquad \mathit{rhs}\ \text{does not name it (§11.4.11)} \qquad
       \Gamma, x :^{r}_{[\pi = \mathit{au}]} A \vdash \mathit{rhs} \leadsto M \Leftarrow_{\mathit{sig}\ U} B}
      {\Gamma \vdash \mathit{rhs} \leadsto \lambda x.\, M \Leftarrow_{\mathit{sig}\ \{x : T\}_\pi \to U} (x :^{r}_{\pi} A) \to B}
\;\textsf{(El-Sig-Bind)}
$$

and once the signature's leading implicit and auto binders are used up,
`⇐_sig` is `⇐`. The binders generalisation added (step 2) are bound the
same way, with names no program can write. Where the right-hand side names
an implicit argument itself (equations beginning with `{p}` or `@{p}`), no
binder is bound here: matching binds them (§11.12.3), and the names the
signature gives them stay in scope for the patterns that do not. A definition with no signature
synthesises its type: `Γ ⊢ rhs ⇝ M ⇒ A`, with no generalisation (§11.6.6
refuses what is left unsolved).

A signature whose type ends in a universe (`T : … → Type`) defines a type,
and its body is renamed as a type (§5).

### 11.5.5 Grades worked out from the body

A parameter of a definition that writes no grade, outside a `@linear`
module and of no linear type (§8.4.2 rule 6), has a **grade metavariable** `?g` in its
binder, in the signature (El-Pi) or in the lambda of a definition without one
(El-Lam-Inf). Once the definition is checked, `?g` is settled to the
tightest of `1`, `0..1`, `ω`, in that order, that the parameter's uses allow
(and that each constraint waiting on `?g` allows, with every other unsettled
grade taken at `ω`); never `0`. A parameter of type `()` stays `ω`
(`settle_grade`; G-Settle, §8.4.3). The settled grade is part of the definition's type:

```idris
f : Int -> Int
f x = x

-- f : (_ : [1] Int) -> Int
```

Two alternatives' usages of a variable whose grade is still being worked
out are joined by a grade metavariable of its own, settled with it
(`join_usage`), so a parameter used once in each of two branches is `1`.

**Note.** §8 says what a usage is and when it fits a grade; this section
only says when the grade is chosen.

## 11.6 Metavariables and unification

### 11.6.1 What unification is

`Γ ⊢ A ≐ B` decides that `A` and `B` are convertible (§7), and may solve
metavariables to make them so. It is the conversion check of §7 with one
more case: a metavariable meets a term. Every conversion rule of §7
(β, δ for transparent definitions, η for functions, the lazy η of codata,
the normal forms of natural numbers, grade normal forms, rows) is a rule of
unification too, with both sides weak-head normalised first.

A failure to unify is not an error by itself; the rule that asked decides
(El-Sub refuses the program, a search drops a candidate, a split reports a
stuck index).

### 11.6.2 The pattern fragment

A conforming implementation **must** solve every equation in Miller's
*pattern fragment*:

$$
\dfrac{x_1, \ldots, x_n\ \text{distinct variables bound in}\ \Gamma \qquad
       ?\alpha \notin \mathrm{FMV}(t) \qquad
       \mathrm{FV}(t) \subseteq \{x_1, \ldots, x_n\} \cup \mathrm{dom}(\Gamma_{?\alpha}) \qquad
       \Gamma_{?\alpha} \vdash \lambda \bar{x}.\, t : T_{?\alpha}}
      {\Gamma \vdash ?\alpha\ x_1 \cdots x_n \doteq t \quad \text{solves}\ ?\alpha := \lambda x_1 \ldots x_n.\, t}
\;\textsf{(El-U-Pattern)}
$$

(and symmetrically, `t ≐ ?α x̄`). `FMV` is the free metavariables, `FV` the
free variables, `Γ_{?α}` and `T_{?α}` the context and type `?α` was made
with. The second premise is the **occurs check** and the third the **scope
check**; either failing makes the equation fail. The solution is unique when
it exists.

**Pruning.** Where `t` mentions a metavariable `?β ȳ` applied to variables
some of which `?α`'s solution may not mention, `?β` is first solved as
`λȳ. ?β′ ȳ′`, with a new `?β′` taking only the `ȳ′` that are allowed, and the
equation tried again (`narrow_to`). Pruning is not done where `?β`'s type
mentions what it would drop. An implementation **must** prune in this way:
it is what lets a metavariable made inside a lambda or a handler's clause
meet one made outside it.

**What a solution keeps.** The solution is `t` as it was given, a definition
by its name rather than what it unfolds to; only if that fails the scope
check is `t` unfolded and tried again. (This is not observable in what a
program computes, only in how a type is shown.)

**Size.** The solution must be in the universe `?α`'s type allows: an
implicit argument `{a : Type}` given `Type` is refused ("universe too
large: … would be Type 1, which is in Type 2"), §7.

### 11.6.3 Other problems that must be solved

Beyond El-U-Pattern, a conforming implementation **must** solve:

* **rows** of effects as §9 says (Leijen's row unification): a row
  variable that is a metavariable is solved with what the other side has
  more, and two open rows each get the other's extra effects and one fresh
  tail;
* **natural numbers** in their normal forms (§7, `nats.rs`): a
  metavariable that is all one side has left of a sum is solved, so
  `Vec (?n + 1) a ≐ Vec 3 a` solves `?n := 2`;
* **grades**: a grade metavariable alone against a grade (`?r ≐ 2`). Grade
  arithmetic is compared in normal form and **not** solved: `?r + 1 ≐ 3` is
  a failure (§8);
* **placeholders** (§11.2.3): a placeholder for a search not yet made, met
  by unification with a term `t` in its context, is solved with `t`, and
  the search is not made (`unify` on a placeholder in `unify.rs`): so `size
  m`, with `m : MapBy k o v`, is given `o` itself.

Anything else — a metavariable applied to something that is not a list of
distinct variables, `?α 0 ≐ Int` — is outside what must be solved. An
implementation must not solve such a problem by guessing: it either
postpones it (§11.6.4) or fails. **[D-11.1]**

### 11.6.4 Postponement

A subsumption (El-Sub) or a check that fails while one of its sides is
**stuck on a metavariable** is postponed rather than refused
(`postpone`). A type is stuck on a metavariable, to depth `d` (3 in the Rust
compiler), when it is a metavariable applied to a non-empty spine; or a
definition, primitive or `case` that would compute but for a metavariable;
or a data type, function type or computation type with such a part within
`d` constructors.

Postponed problems are tried again, all of them, whenever the definition
reaches a point that settles (§11.6.6), until a round solves none; those
still failing at the end of the definition are refused as type mismatches.

**Example.** In `f _ 5` with `f : (b : [0] Int → Type) → b 0 → Int`, the
problem `?b 0 ≐ Int` is outside the pattern fragment and nothing else
solves `?b`, so it is refused: "expected ?0 0, but this has type Int", with
the hole unsolved. With `f _ (\(n : Int) → n)` and the type `((n : Int) →
b n) → Int`, `?b n ≐ Int` is a pattern and `?b := \n → Int`.

### 11.6.5 When metavariables are made

| Made by | Rule | Reported if unsolved as |
| --- | --- | --- |
| an implicit argument | El-Ins-Imp | "could not infer the implicit argument `x`" |
| an unannotated binder's type | El-Lam-Inf | "could not infer the type of the binder `x`" |
| a hole `_` | El-Hole-Chk, El-Hole-Inf | "unsolved hole: `_ : A`, and nothing determines it" |
| a function's type, its argument, result and row | El-App-Flex | as the argument or result of that function |
| an omitted type | §11.3.10 | generalised (§11.5.4), else "the signature does not say …" |
| a box's grade | El-Box-Inf | as a grade (§8) |
| a parameter's grade | §11.5.5 | never: it is settled |
| a sequence's element type | §11.15 | as the type of the elements |
| a placeholder | §11.7.5, §11.16.3, §11.17 | by its search, literal or name |

### 11.6.6 Settling and the end of a definition

What a definition put off is settled at fixed points (`settle_deferred`,
`settle_autos_in`):

* **After each application** (El-App), each waiting search whose type has
  become known (§11.7.5), except those that wait for the end of the
  definition, is made, and each waiting literal whose type has become known
  is read (§11.16.3), so that `2 + 2` in a type computes before the rest of
  the definition is checked (as Lean synthesises an application's instances
  once its arguments are elaborated).
* **At the end of a definition** (and of a signature, §11.5.4, and of the
  program's expression), repeatedly, until a round makes no progress:
  literals whose types are known are read; searches whose types are known
  are made; literals whose type is a bare unsolved metavariable that nothing
  else will determine are read at their defaults (`settle_free_literals`);
  each overloaded term put off is tried again against what is now known of
  its type, and chosen if one meaning fits (§11.17). Then, once: every
  remaining literal is read, at its default if its type is still unknown;
  every remaining search is made, or refused if its type is still not known
  ("cannot tell what to look for"); every overloaded term with several
  meanings still fitting is refused ("ambiguous"); postponed problems are
  tried once more and those that fail refused (§11.6.4); grade
  metavariables of parameters are settled (§11.5.5).
* **Then** every metavariable made in the definition that is still
  unsolved is refused, as §11.6.5 says. A definition with an unsolved
  metavariable is not accepted: there is no generalisation of a definition's
  body, only of its signature.

The order matters where one deferred thing waits on another, and the rounds
are what make the result independent of the order in which they were put
off, within one definition. Across definitions there is no such freedom:
each is settled before the next is checked (§11.2.6).

## 11.7 Auto arguments and instance search

### 11.7.1 Auto binders and hints

An **auto binder** `{auto x : A} →`, or `C ⇒` (El-D-Constraints), is an
implicit binder whose argument is not worked out by unification but
**found by search**, as Idris finds them. Its default grade is `ω`: what is
found is used at run time unless the binder says otherwise (`{auto p : [0]
LTE n m}`).

A **hint** is a top-level definition marked `@hint`, or an unnamed instance
(§11.8.4), in the package or a package it depends on. Its type, past its
implicit and auto binders, is what it can give. A **named** instance
(`instance x : C Int where`) is not a hint.

### 11.7.2 Insertion

$$
\dfrac{\Gamma \vdash \mathit{search}(A) \leadsto N \qquad \Gamma \vdash M\,\lceil N\rceil_r : B[N/x] \rhd M' : C}
      {\Gamma \vdash M : (x :^{r}_{\mathit{au}} A) \to B \rhd M' : C}
\;\textsf{(El-Ins-Auto)}
$$

with "search" meaning: made now if `A` is known, else put off (§11.7.5).
Whatever `N` uses of the auto binders in scope is charged to them, at grade
`r` (§8; an erased argument charges nothing).

### 11.7.3 An auto argument given by hand

$$
\dfrac{\Gamma \vdash f \leadsto F \Rightarrow A_f \qquad
       \Gamma \vdash F : A_f \rhd_i F' : (x :^{r}_{\mathit{au}} A) \to B \qquad
       \Gamma \vdash a \leadsto N \Leftarrow A}
      {\Gamma \vdash f\ @\{a\} \leadsto F'\,\lceil N\rceil_r \Rightarrow B[N/x]}
\;\textsf{(El-AutoApp)}
$$

`f @{a}` gives `f`'s next auto argument: the implicit arguments before it
are inserted (`▷ᵢ`), not searched. In `f x @{a}`, the auto arguments after
`x` are not inserted by El-App (`auto_given`), so `@{a}` gives the first of
them. A function whose type has no auto binder there is refused ("no auto
argument is taken here").

In a pattern, `@{p}` matches the auto argument the type binds next
(§11.5.3).

### 11.7.4 The search

`Γ ⊢ search(A) ⇝ M` is defined when `A` has no unsolved metavariable in it
(`known`). It tries, in this order (`search` in `auto.rs`):

1. **The auto binders in scope, innermost first.** For each `y :_{auto} B`
   in `Γ`, from the right: `y` itself, and then, if `B` is a trait's record
   type, each superclass record reachable inside it through superclass
   projections (`#super0`, …, and theirs in turn, §11.8.2). Each such
   candidate `N : B′` is tried by El-Cand. **The first that fits is taken**;
   there is no ambiguity among auto binders.

$$
\dfrac{y :^{q}_{\mathit{auto}} B \in \Gamma \qquad \pi\ \text{a path of superclass projections}\ (\text{possibly empty}) \qquad
       \Gamma \vdash \mathit{cand}(\pi(y) : \pi(B), A) \leadsto M \qquad \text{no binder to the right of}\ y\ \text{fits}}
      {\Gamma \vdash \mathit{search}(A) \leadsto M}
\;\textsf{(El-Search-Local)}
$$

2. **Otherwise the hints.** Every hint `h : H` is a candidate, tried by
   El-Cand; **exactly one** must fit.

$$
\dfrac{\text{no auto binder fits} \qquad \{h \mid \Gamma \vdash \mathit{cand}(h : H_h, A)\ \text{succeeds}\} = \{h_0\} \qquad \Gamma \vdash \mathit{cand}(h_0 : H_{h_0}, A) \leadsto M}
      {\Gamma \vdash \mathit{search}(A) \leadsto M}
\;\textsf{(El-Search-Hint)}
$$

   None fitting is refused ("nothing in scope gives a `A`"); two or more fitting is
   refused ("more than one hint gives a `A`", listing them).

**A candidate** `N : H` fits `A` when (`apply_candidate`):

$$
\dfrac{H = \{\bar{z} : \bar{C}\}_{\mathit{im/au}} \to H_0 \qquad
       \bar{?\gamma}\ \text{fresh for the implicit}\ \bar{z},\ \text{placeholders for the auto}\ \bar{z} \qquad
       H_0\ \text{pure} \qquad
       \Gamma \vdash H_0[\bar{?\gamma}/\bar{z}] \doteq A \qquad
       \Gamma \vdash \mathit{search}_{d+1}(C_i[\ldots]) \leadsto N_i\ \text{for each auto}\ z_i}
      {\Gamma \vdash \mathit{cand}_d(N : H, A) \leadsto N\,\bar{?\gamma}\ldots\bar{N_i}}
\;\textsf{(El-Cand)}
$$

That is: the candidate's implicit arguments are made metavariables, its auto
arguments placeholders; what it then gives is unified with `A`; and only
then are its own auto arguments searched for, one level deeper, in order,
each now that unification has said what it is for. A candidate whose type,
past its binders, is a computation with effects fits nothing. A search more
than **16** levels deep is refused ("nothing in scope gives …", the search having gone too deep), so a
hint for `Show a` wanting `Show a` ends. Trying a candidate that does not
fit has no effect on `Σ` (it is tried on a copy and rolled back).

**Note.** The Rust compiler first discards candidates whose head constant
and first argument's head plainly cannot match `A`'s (`compatible`), and
tries hints in the order of their uniques; neither is observable, since
exactly one hint must fit.

**Example.** `say (1 :: 2 :: Nil)` wants `Describe (List Int)`: the hint
`describeList : {a : Type} → Describe a ⇒ Describe (List a)` fits with
`?a := Int`, and then searches for `Describe Int`, which `describeInt`
gives. Inside `items : {a : Type} → Describe a ⇒ List a → String`, `say x`
finds `items`' own auto binder (step 1) and looks at no hint.

**What search finds is any type's inhabitant.** The search is for a type,
not only a trait's record, so a hint may give a proof (`LTE n m` by
`zeroLTE`, `succLTE`), and an erased auto binder `{auto p : [0] LTE n m}`
asks for one that is never computed.

### 11.7.5 Searches put off

A search is made at once when its type is known. Otherwise it is put off,
and `N` is a placeholder `?π` (`auto_argument_in`):

$$
\dfrac{A\ \text{has an unsolved metavariable, or}\ x\ \text{is determined later} \qquad ?\pi\ \text{a fresh placeholder}}
      {\Gamma \vdash \mathit{search}(A) \leadsto\ ?\pi \quad \text{(put off)}}
\;\textsf{(El-Search-Defer)}
$$

* A search waits until its type is known, and is made at the next point
  that settles (§11.6.6). A search whose type is never known is refused
  ("cannot tell what to look for") — a search does not choose
  `?a` in `Show ?a`.
* An auto binder `x` is **determined later** when the rest of the
  function's type mentions `x` as an argument of a data type (`{auto o : Ord
  k} → MapBy k o v`, `determines`). Its search waits for the end of the
  definition, so that unification with what the call is given may solve the
  placeholder first (§11.6.3); only if nothing does is a search made.
* A placeholder solved by unification is not searched for.

So in `let xs = Nil in say (4 :: xs)`, the element type of `xs` is known
only once `4` is read, and the search for `Describe ?a` waits for it.

### 11.7.6 The search term

`⟨search⟩` is the term "what a search for the type wanted finds". It is made
only by the renamer, for a superclass field an instance does not give
(§11.8.4). Checked against `A`, it is `search(A)`; synthesised, its type is
a fresh metavariable and the search waits for it.

$$
\dfrac{\Gamma \vdash \mathit{search}(A) \leadsto M}{\Gamma \vdash \langle\mathit{search}\rangle \leadsto M \Leftarrow A}
\;\textsf{(El-SearchTerm)}
$$

## 11.8 Traits and instances

A trait is a record of its methods, found by search; an instance is a hint
whose value is that record. This is how Idris elaborates interfaces, and
nothing about traits survives into Core: a trait is a data type with one
constructor (§11.9), a method a function, an instance a constant.

### 11.8.1 Trait declarations

A trait declaration (§4)

```
trait (S₁, …, Sₖ) => C (a₁ : K₁) … (aₙ : Kₙ) where
  m₁ : T₁ ; … ; mⱼ : Tⱼ           -- methods, each with a signature
  G₁ : K′₁ ; …                     -- associated types: an upper-case name whose type ends in a universe
  mᵢ p… = e ; …                    -- defaults: equations for some methods
```

(a parameter written `a` has kind `Type`) is rewritten as follows
(`trait_parts` in the parser). Write `C ā` for `C a₁ … aₙ`, and `T̂` for `T`
with each associated type `G` it mentions replaced by `C.G self`.

$$
\dfrac{\cdots}
{\begin{array}{l}
\texttt{trait}\ \bar{S} \Rightarrow C\ \bar{a}\ \texttt{where}\ \ldots \;\mapsto\\
\quad \texttt{record}\ C\ \bar{a} = \{\ \#\texttt{super}_0 : S_1, \ldots, \#\texttt{super}_{k-1} : S_k,\ m_1 : T_1, \ldots, G_1 : K'_1, \ldots\ \}\ \ (\text{marked a trait})\\
\quad m_i : \{\bar{a} : \bar{K}\} \to \{\texttt{auto self} : C\ \bar{a}\} \to \hat{T}_i \qquad m_i = C.m_i\ \texttt{self}\\
\quad G_i : (\bar{a} :^{0} \bar{K}) \to \{\texttt{auto self} : C\ \bar{a}\} \to K'_i \qquad G_i\ \bar{a}\ @\{\texttt{self}\} = C.G_i\ \texttt{self}\\
\quad C.\#m_i : \{\bar{a} : \bar{K}\} \to \{\texttt{auto self} : C\ \bar{a}\} \to \hat{T}_i \qquad C.\#m_i\ p\ldots = e\ \ (\text{for each method with a default})
\end{array}}
\;\textsf{(El-D-Trait)}
$$

* The **record** is §11.9's, its fields the superclasses first, then the
  methods and associated types in the order written. Each field's type may
  mention the fields before it. In the record's constructor type, the
  superclass fields are auto-marked (§11.2.2), so a method's type may use a
  superclass's methods by search.
* A **method** is a function of the trait's parameters (implicit, erased)
  and of the record found for them (`self`, auto, grade `ω`), which reads its
  field. So `describe : {a : Type} → Describe a ⇒ a → String`.
* An **associated type** takes the trait's parameters explicitly and
  erased, since nothing in its type says which instance it is of: outside the
  trait, `Elem c` is the element type of `c`'s instance. Inside the methods'
  types it is the instance's own, `C.Elem self`.
* A **default** is a definition `C.#m` of the method's type, whose
  equations are the default's. It is used by an instance that leaves `m` out
  (§11.8.3).
* A default for a name that is no method is refused; a method written
  `@native` is refused.
* The record lives in `Type 1` if any field is a type or binds one (§11.9.1).

A trait may have several parameters, and a parameter may be a value, an
instance even: `LawfulOrd a o` with `o : Ord a` is an ordinary trait whose
second parameter is a dictionary, and a binder `{auto l : LawfulOrd a o}`
is searched for like any other.

### 11.8.2 Superclasses

A superclass is a field. Two consequences:

* an instance of `C` has, inside it, its superclasses' instances, which the
  instance's declaration finds by search unless it gives them (§11.8.3);
* an auto binder `y : C t` in scope offers, to a search, `y` and each
  superclass record reachable through its `#super` fields, transitively
  (El-Search-Local): `louder : {a : Type} → Loud a ⇒ a → String` may call
  `describe x` when `Describe` is `Loud`'s superclass.

`(S₁, S₂) ⇒ C a` is the same as `S₁ ⇒ S₂ ⇒ C a` (El-D-Constraints), each a
field in that order.

### 11.8.3 Instance declarations

An instance declaration (§4)

```
instance (x :)? H where
  m p… = e ; …
```

where the head `H` is, past its constraints and implicit binders, a trait
`C` applied to arguments `t₁ … tₙ`, is rewritten as (`instance_parts`,
`record_of` in the renamer):

$$
\dfrac{i = \begin{cases} x & \text{if named}\\ \#\texttt{instance@}k & \text{otherwise}\end{cases}}
{\texttt{instance}\ (x :)?\ H\ \texttt{where}\ \overline{eqs} \;\mapsto\;
 i : H \qquad i = C.C\ \{t_1\} \cdots \{t_n\}\ v_1 \cdots v_f \qquad (\texttt{@hint}\ i\ \text{if unnamed})}
\;\textsf{(El-D-Instance)}
$$

The record's constructor is given the trait's arguments by hand, so each
field is checked against a known type, and the fields `v₁ … v_f` in their
declared order, where for the field `f`:

| The instance … | `v` for the field |
| --- | --- |
| gives the method `m` by equations of arity 0 | the right-hand side (guards: `case () of {() \| g → e …}`) |
| gives it by equations of arity `≥ 1` | `match{the equations}` (§11.12) |
| leaves out a superclass field | `⟨search⟩` (El-SearchTerm) |
| leaves out a method with a default that is a function | `λd. C.#m @{i} d` |
| leaves out a method with a default that is not a function | `C.#m @{i}` |
| leaves out a method with no default | refused: "`C` is missing `m`" |

The default is given the instance being built, `@{i}`, not one found by
search; under a lambda when the method is a function, so that the instance
is not needed to make itself. An instance that writes a signature, or an
equation of a name that is no field of the trait, or equations of one method
with different numbers of patterns, is refused.

The lower-case names `H` mentions that nothing binds are bound by
El-D-SigBind, as in any signature, and its constraints are auto binders:
inside the methods, by El-Sig-Bind, a search finds them. A recursive call
of a method at another type, `describe xs` in `instance Describe a ⇒
Describe (List a)`, finds the instance itself as a hint.

Instances may be written anywhere in a module, before or after what uses
them; an instance whose fields' types are written later finds those types'
instances, and two types' instances may want each other (the SCC order of
§11.2.6 puts them in one group).

### 11.8.4 Method calls

A method call needs no rule of its own. `describe 3` is El-App on the
method `describe : {a : Type} → {auto self : Describe a} → a → String`:
El-Ins-Imp gives `?a`, El-Ins-Auto puts off `search(Describe ?a)`, the
argument `3` (a literal waiting for its type, §11.16) and the end of the
definition settle `?a := Int`, and the search finds the instance. The Core
is `describe Int i 3`, which unfolds to `Describe.describe i 3`.

**Note.** The Rust compiler replaces a call of a method at a known instance
whose field is a constant or primitive by that constant (`specialize`):
`(+) {Int} addInt x y` is the primitive `x + y`. The two are convertible,
so this is not observable.

### 11.8.5 Coherence

For every **unnamed** instance `i : H` that a package declares, with `C`
its trait and `D` the head constant of its first argument (if a declared
type), a conforming implementation **must** refuse the program if
(`check_instances` in `auto.rs`):

* **orphan**: neither `C` nor `D` is declared in the package ("an
  instance … cannot be here"). The built-in and prelude types are Std's, so
  only Std gives their instances of Std's traits;
* **overlap**: another unnamed instance `j` of `C`, of the package or any
  package it depends on, has a type that unifies with `i`'s, both with their
  implicit and auto binders made fresh metavariables ("this instance …
  overlaps another").

So a search for a trait's record never has two instances to choose from.
**Named** instances are exempt from both: they are never searched for, and
are given by hand, `f @{loud}`. Hand-written `@hint` definitions are not
instances and are not checked for overlap; two that both fit a search make
that search ambiguous (El-Search-Hint).

**Visibility.** Which instances a search may find is: every hint of the
package and of the packages it depends on, whatever the module's `use`s say.
**[D-11.2]**

### 11.8.6 The prelude's traits

Some surface forms are calls of prelude trait methods, and so elaborate by
search like any other:

| Form | Trait (method) |
| --- | --- |
| `+` `-` `*` `/` `%` | `Add` (`+`), `Sub` (`-`), `Mul` (`*`), `Divide` (`/`), `Rem` (`%`) |
| `==` `!=` | `PartialEq` |
| `<` `>` `<=` `>=` | `PartialOrd` (superclass `PartialEq`) |
| a numeric literal at a non-numeric type | `Integer` (`fromInt`), `Floating` (`fromFloat`), §11.16 |
| a sequence literal at a type without `@seq` | `Sequence` (`fromList`, `Element`), §11.15 |
| `${e}`, `${e:?}` | `Display` (`display`), `Debug` (`debug`), §11.3.6 |

`Num` has `Add`, `Sub` and `Mul` as superclasses and no method; `Integer`
has `Num` and `PartialOrd`; `Floating` has `Num`. The prelude's instances at
`Int` and the other primitive types are the primitives. `++` is the string
primitive, not a trait method.

### 11.8.7 Derived instances

`@derive(Display, Debug, PartialEq, PartialOrd)` and derives written in
Idyll write instance declarations, which are then elaborated as this
section says. What they write is §13's.

## 11.9 Records

### 11.9.1 Declarations

A record is a data type with one constructor, named for the type, whose
fields have names (`record_parts` in the parser):

$$
\dfrac{\hat{T}_i = T_i[R.f_j\ \texttt{self} / f_j]_{j < i}}
{\begin{array}{l}
\texttt{record}\ R\ \bar{a} = \{ f_1 : T_1, \ldots, f_n : T_n \} \;\mapsto\\
\quad \texttt{data}\ R\ \bar{a}\ (: \texttt{Type 1})?\ \texttt{where}\ R : (f_1 : T_1) \to \cdots \to (f_n : T_n) \to R\ \bar{a}\\
\quad R.f_i : (\texttt{self} : [0..1]\ R\ \bar{a}) \to \hat{T}_i \qquad R.f_i\ (R\ \_ \cdots f_i \cdots \_) = f_i \qquad (1 \le i \le n)
\end{array}}
\;\textsf{(El-D-Record)}
$$

* Each field's type may mention the fields before it, which makes a record
  a dependent pair with names (`record Sized = { size : Nat, items : Vec size
  Int }`); in a projection's type such a mention is the earlier field read off
  `self`: `Sized.items : (self : [0..1] Sized) → Vec (Sized.size self) Int`.
* The constructor takes each field at the constructor-field default (`[1]`,
  §7) and the type's parameters implicitly and erased, as any constructor.
* A projection takes the record at `[0..1]`: reading one field drops the
  others (§8).
* The record lives in `Type 1` when a field's type is a universe or a
  function to one, or binds a type at any depth of its arrows
  (`quantifies_over_type`); otherwise in `Type`.
* A field whose `@cfg` does not hold is not one (§13).
* The constructor and the projections live under the type, as `R.R` and
  `R.f`; the bare `R` is the type where a type is written and the constructor
  elsewhere (§5).

### 11.9.2 Construction

$$
\dfrac{\{g_1, \ldots, g_m\} = \{f_1, \ldots, f_n\}\ \text{(each once)} \qquad e_{f_i}\ \text{the value given for}\ f_i}
      {R\ \{ g_1 = e_{g_1}, \ldots, g_m = e_{g_m} \} \;\mapsto\; R.R\ e_{f_1} \cdots e_{f_n}}
\;\textsf{(El-D-RecordLit)}
$$

The values are put in the order the fields are declared, and so computed in
that order (§12), whatever order they are written in. A field written as
its name alone, `R { x }`, is `R { x = x }` (a pun). A field not given, given
twice, or not a field of `R` is refused. `R` may be written with a path
(`Geometry.Point { … }`). The result is then elaborated as an application
(El-App), so each value is checked against its field's type, with the
fields before it substituted.

### 11.9.3 Projection

`e.f`, with `f` lower-case, is the projection of the record that has a
field `f` (`projection` in the renamer):

$$
\dfrac{R\ \text{the one record with a field}\ f}{e.f \;\mapsto\; R.f\ e}
\;\textsf{(El-D-Proj)}
$$

The records looked at are those whose names are in scope; if none of them
has the field, every record the module may see (one it could name with a
path, or another package's `@pub` one). If several records have a field
`f`, `e.f` is an **overloaded** application, one meaning per record, and
§11.17 chooses the one whose type `e` has; if `e`'s type is not known by the
end of the definition, the program is refused, asking for an annotation
`(e : R).f` or for `R.f e`.

`e.D`, with `D` upper-case, is a codata projection (§11.11.4). `p.x.y` is
`(p.x).y`.

### 11.9.4 Update

$$
\dfrac{R\ \text{the record of}\ e\text{'s type} \qquad \{g_1,\ldots,g_m\} \subseteq \{f_1, \ldots, f_n\} \qquad y_i\ \text{fresh}}
      {\{ e \mid g_1 = v_1, \ldots, g_m = v_m \} \;\mapsto\;
       \texttt{case}\ e\ \texttt{of}\ \{ R\ p_1 \cdots p_n \to R.R\ u_1 \cdots u_n \}}
\;\textsf{(El-Update)}
$$

where `pᵢ = _` and `uᵢ = v_j` if `fᵢ = g_j`, and `pᵢ = yᵢ`, `uᵢ = yᵢ`
otherwise. So the update is a new record, `e` is taken apart (and must be
something that may be: `[0..1]` or more, §8), and the new values may change
what a parameter is: `{ b | item = "one" }` makes a `Box String` of a `Box
Int`, since the result is built by the constructor again.

When exactly one record has every field named, the renamer makes this
`case` itself. When several do, the renamer makes one such `case` for each
(`TermKind::Update`), and the checker synthesises `e`'s type, which must be
known where the update is written, and elaborates the one for that record
(`update_by_type`); the others are not checked. **[D-11.3]**

A field given by its name alone is a pun, `{ p | x, y = 2 }` being `{ p | x
= x, y = 2 }`, but `{ p | x }`, one field and a pun, is a row (`{Log |
e}`), and as an update is refused ("a record update says what a field
becomes").

### 11.9.5 Patterns

$$
\dfrac{}{R\ \{ g_1 = p_1, \ldots \} \;\mapsto\; R\ q_1 \cdots q_n \quad (q_i = p_j\ \text{if}\ f_i = g_j,\ \text{else}\ \_)}
\;\textsf{(El-D-RecordPat)}
$$

A field not named is matched by anything; `R { x }` binds `x`. A record
pattern is a constructor pattern and is matched as §11.12 says; it may be a
lambda's or a `let`'s binder (§11.3.7).

## 11.10 Tuples and unit

A tuple is the prelude's `data Pair a b = Pair a b` (El-D-Tuple), in a term,
a pattern and a type alike; `(a, b, c)` is `(a, (b, c))`, so whatever works
on a pair works on every tuple. There is no tuple of one; `(e)` is `e`. `()`
is a literal of the primitive unit type, and `()` where a type is wanted is
that type (`(TermKind::Lit(Lit::Unit), Value::Type(_))` in `check`):

$$
\dfrac{}{\Gamma \vdash () \leadsto () \Rightarrow \mathsf{Unit}}
\;\textsf{(El-Unit)}
\qquad
\dfrac{}{\Gamma \vdash () \leadsto \mathsf{Unit} \Leftarrow \mathsf{Type}_\ell}
\;\textsf{(El-UnitTy)}
$$

A tuple of constraints before `=>` is not a tuple (El-D-Constraints).

## 11.11 Codata and copatterns

Codata types, their destructors, productivity and their conversion are §7's
(docs/CODATA.md). This section says how the surface forms elaborate.

### 11.11.1 Declarations

```
codata T (a : K) … (: Type ℓ)? where
  D : (self : [g] T ā) → U ; …
```

Each destructor's first explicit argument is the value it observes. If the
declaration writes no grade for it, the grade is `[0..1]` (`observing` in
the parser): an observation drops what it does not look at. The type's
parameters are implicit and erased arguments of each destructor, before the
value. A destructor that binds a type makes its codata type `Type 1` when no
kind is written. A codata type takes parameters only, no indices; one
declared with a kind that has arguments is refused. Destructors are
upper-case and live under their type, `Stream.Head`.

### 11.11.2 `cocase`

$$
\dfrac{}{\texttt{cocase}\ \{ D_1\ \bar{p}_1 \ \mathit{rhs}_1;\ \ldots;\ D_k\ \bar{p}_k\ \mathit{rhs}_k \} \;\mapsto\; \mathsf{match}\{ .D_1\ \bar{p}_1\ \mathit{rhs}_1;\ \ldots;\ .D_k\ \bar{p}_k\ \mathit{rhs}_k \}}
\;\textsf{(El-D-Cocase)}
$$

A `cocase` is a function of no arguments defined by equations, each of
which starts with a copattern `.D` (`PatKind::Proj`); the patterns after it
are for what `D` takes after the value. Its right-hand sides are `-> e` or
guards, as a `case`'s. An empty `cocase` is the value of a codata type with
no destructors.

### 11.11.3 Copattern equations

$$
\dfrac{}{(f\ \bar{p}).D_1 \ldots D_m\ \bar{q} = e \;\mapsto\; \text{the equation of}\ f\ \text{with patterns}\ \bar{p}\ .D_1 \ldots .D_m\ \bar{q}}
\;\textsf{(El-D-Copattern)}
$$

`((f p).D q).E r = e` is the equation `f p .D q .E r = e`, and a definition
of no arguments projects its own name, `ones.Head = 1`. A copattern's `.`
follows `)` or the defined name, so it is never a dot pattern. Equations for
different cases may be plain or copatterns; for one case they may not mix
(refused: "an argument where a destructor is observed"). A copattern
equation with `with` does not parse (§4).

Both forms are matched by §11.12, whose result split (El-M-Result) makes the
Core `cocase`.

### 11.11.4 Projection and destructors as functions

$$
\dfrac{\Gamma \vdash e \leadsto M \Rightarrow T\ \bar{A} \qquad D\ \text{a destructor of}\ T}
      {\Gamma \vdash e.D \leadsto M.D \Rightarrow U[\bar{A}/\bar{a}, M/\mathit{self}]}
\;\textsf{(El-Proj)}
$$

`e.D` is renamed to the destructor applied, `T.D e` (of the codata types in
scope with a destructor `D`, the one of `e`'s type, chosen by name), and a
destructor applied to its type's parameters and to the value it observes is
the Core projection `M.D` (`projected`). `T.D` alone is a constant of the
destructor's type and may be passed as a function; applied, it is a
projection again. What `U` takes after the value is applied as usual, and its
effects are whoever observes it's.

**Example.** `(nats 3).Tail.Tail.Head` is `(((nats 3).Tail).Tail).Head`,
which computes to `5`.

Both compilers implement this section: IdyllBoot's port of codata has
landed (docs/CODATA-PORT.md), though docs/CODATA.md still says it has
none. **[D-11.4]**

## 11.12 Equations, `case` and matching

Definitions by equations, `case`, `cocase` and the binders of §11.3.7 are
all elaborated by one **match compiler** to Core case trees, following
Cockx and Abel, *Elaborating Dependent (Co)pattern Matching* (ICFP 2018),
copatterns included (`matching.rs`).

### 11.12.1 What is matched

The patterns (§4, after El-D-RecordPat, El-D-Tuple and sequence patterns,
§11.15) are, after renaming:

```
p ::= x | _ | ℓ | c p₁ … pₙ | x@p | .e | {p} | @{p} | .D | #[] | #[p, q…]
```

A variable `x` names what it is matched against; it is another name for it,
not a new variable, so its uses are that thing's uses. `_` matches
anything. A literal `ℓ` is a number (read at the type matched, §11.16), a
string, a character, `True`, `False` or `()`. `c p₁ … pₙ` is a constructor
and patterns for its **explicit** arguments; its implicit arguments are not
written, and are known from the type. `x@p` matches `p` and names the whole
`x`. `.e` (a dot pattern) is what matching has already worked out must be
there, `e`. `{p}` and `@{p}` are an implicit and an auto argument (§11.5.3).
`.D` is a copattern (§11.11). A lower-case name or path applied to patterns,
or a lower-case name that means a `@match_pattern` definition, is §11.14's.

### 11.12.2 Problems

A **clause** is a list of patterns and a right-hand side: `= e` (`-> e` in a
`case`), guards `| g = e …`, `impossible`, or `with` (§11.13). The equations
of a definition are clauses of `n` patterns each, `n` its number of explicit
patterns; equations with another number of explicit patterns are refused
(`ClauseArity`) and set aside. A `case e of alts` is clauses of one pattern
each against the scrutinee.

A **problem** is a clause on its way through: its patterns not yet given a
target (`pending`), a set of **constraints** `p /? t`, each a pattern and
the target it is matched against (a variable of the context, or a value
unification worked out), the **bindings** `x ↦ t` it has settled, and the
dot patterns `.e /? t` to check once it wins. A **match problem** `P` is the
clauses' problems, in the order written. `Γ ⊢ P ⇝ M ⇐ A` elaborates it
against the goal `A`, and

$$
\dfrac{\Gamma \vdash [\,\langle \bar{p}_i \mid \emptyset \rangle \Rightarrow \mathit{rhs}_i\,]_{i} \leadsto M \Leftarrow A}
      {\Gamma \vdash \mathsf{match}\{\overline{\bar{p}_i\ \mathit{rhs}_i}\} \leadsto M \Leftarrow A}
\;\textsf{(El-Match)}
$$

$$
\dfrac{\Gamma \vdash s \leadsto S \Rightarrow B_0 \qquad \Gamma \vdash S : B_0 \rhd S' : B \qquad
       \Gamma, z :^{q} B \vdash [\,\langle \emptyset \mid p_i /?\, z \rangle \Rightarrow \mathit{rhs}_i\,]_{i} \leadsto M \Leftarrow A}
      {\Gamma \vdash \texttt{case}\ s\ \texttt{of}\ \{\overline{p_i\ \mathit{rhs}_i}\} \leadsto \texttt{let}\ z = S'\ \texttt{in}\ M \Leftarrow A}
\;\textsf{(El-Case)}
$$

When the scrutinee `s` is a variable `y` of `Γ` (and not a thunk forced to
be matched, nor an effectful top-level definition), it is matched **where it
is**: `z` is `y` itself, no `let` is made, and what matching learns of `y`
refines the goal and every other variable's type (`case_of`). Otherwise
`z` is a new variable, whose grade `q` is worked out as a parameter's is
(§11.5.5) when its type has fields, and `1` otherwise. A `case` with nothing
to check against synthesises: its goal `A` is a fresh metavariable.
A `case` one of whose alternatives is a Boolean literal requires `s : Bool`
(so `if 1 then …` is "expected Bool"). Before matching, a scrutinee whose
type is not yet known is given the data type of the first constructor
pattern among the alternatives, its parameters to be worked out
(`refine_to_pattern`).

A definition by equations with no signature synthesises its type from its
clauses, starting from a function type of `n` arguments of unknown types
(`infer_match`).

### 11.12.3 The rules

The **first** problem decides each step. The rules are tried in this order.

**Intro.** The first problem has a pending pattern, and the goal is a
function type: its argument is bound, and each problem's next pending
pattern that is for this binder becomes a constraint on it.

$$
\dfrac{A = (x :^{r}_{\pi} B) \to C \qquad
       P' = [\,\langle \bar{q} \mid E, p /? x \rangle\ \text{if the next pending pattern}\ p\ \text{is for}\ \pi;\ \langle p\bar{q} \mid E \rangle\ \text{otherwise}\,] \qquad
       \Gamma, x :^{r}_{[\pi = \mathit{au}]} B \vdash P' \leadsto M \Leftarrow C}
      {\Gamma \vdash P \leadsto \lambda x.\, M \Leftarrow A}
\;\textsf{(El-M-Intro)}
$$

A pattern is *for* an explicit binder if it is not `{p}` or `@{p}`; `{p}`
is for an implicit binder, `@{p}` for an auto one. An implicit or auto
binder that the next pattern is not for is bound with no name and nothing
matched against it, and its name in the signature, if the definition has
one, stays in scope (§11.5.4). A goal that is an unsolved metavariable is
unified with a function type first. Patterns left over when the goal is no
function type are refused.

**Done.** The first problem has no pending pattern, and each constraint is
settled: a variable or `_` (bound or dropped), `x@p` (bound, and `p`
constrained), or a constructor or literal that agrees with a target whose
value is known to be that constructor or literal (its fields constrained in
turn). Then the clause has won:

$$
\dfrac{\text{each constraint of the first problem is settled, with bindings}\ \theta \qquad
       \Gamma\theta \vdash \mathit{dots} \qquad
       \Gamma\theta \vdash \mathit{rhs} \leadsto M \Leftarrow A}
      {\Gamma \vdash [\,\langle \emptyset \mid E \rangle \Rightarrow \mathit{rhs},\ \ldots\,] \leadsto M \Leftarrow A}
\;\textsf{(El-M-Done)}
$$

`Γθ` has each name the clause binds as an alias of its target; a name bound
to a value that unification worked out (`k` in `S k`, once the target was
found to be `S (S j)`) is defined, `x := v`, and erased. Each dot pattern
`.e /? t` is checked: `e ⇐` the target's type, `e` pure, and `e ≐ t`, else
refused ("dot mismatch"). Where `rhs` is `= e`, `M` is `e ⇐ A`; guards are
El-M-Guard; `impossible` is El-M-Impossible; `with` is El-M-With (§11.13).

**Fail.** A constructor or literal pattern against a target known to be a
different constructor or literal: the problem does not apply here, and is
dropped.

$$
\dfrac{\text{the first problem has}\ c\,\bar{p} /? t\ \text{with}\ t = c'\,\bar{u},\ c' \neq c\ (\text{or a literal}\ \ne) \qquad \Gamma \vdash P_{\mathit{rest}} \leadsto M \Leftarrow A}
      {\Gamma \vdash [\,\pi_1, P_{\mathit{rest}}\,] \leadsto M \Leftarrow A}
\;\textsf{(El-M-Fail)}
$$

**Split on a constructor.** The first problem has a constructor pattern
against a variable `x` of the context, of a data type `D ū v̄` (`ū`
parameters, `v̄` indices), or of `Bool`. The tree branches on `x`:

$$
\dfrac{\begin{array}{c}
x :^{q} D\,\bar{u}\,\bar{v} \in \Gamma \qquad \text{for each constructor}\ c : \{\bar{u}\} \to \Delta_c \to D\,\bar{u}\,\bar{w}_c\ \text{of}\ D:\\
\Gamma, \Delta_c \vdash (\bar{u}\,\bar{v} \doteq \bar{u}\,\bar{w}_c,\ x \doteq c\,\bar{y}) \Rightarrow U_c, \quad U_c = \begin{cases}
\mathsf{refined}(\Gamma_c, \sigma_c) & \Rightarrow\ \Gamma_c \vdash P\sigma_c \leadsto M_c \Leftarrow A\sigma_c\\
\bot & \Rightarrow\ \text{no alternative}\\
\mathit{stuck} & \Rightarrow\ \text{refused}
\end{cases}
\end{array}}
{\Gamma \vdash P \leadsto \texttt{case}\ x\ \texttt{of}\ \{\, c\,\bar{y} \to M_c \,\}_{c\ \text{not absurd}} \Leftarrow A}
\;\textsf{(El-M-SplitCon)}
$$

The constructor's fields `ȳ` (with its implicit arguments, which a Core
alternative binds too, §6.3.10) become new variables of the context, each at
its field's grade times `q` (§8: fields keep their grade; a value of grade
`0` can be matched only where its type allows one constructor, and its
fields are then `0`). `≐_split` is unification of the variable and the
indices with the constructor and its indices, **whose variables are the
context's**: solving one *refines* the context (Γ_c), defining the variable
as its solution everywhere, in the goal and the other variables' types
alike, and `σ_c` is that substitution, applied to the remaining problems'
targets. This is §7.8.3's unification of indices (`T-Unify-*`), which
treats the context's bound variables as unknowns, and not §11.6's, which
solves metavariables. Two different constructors make the case **absurd**: it cannot
happen and needs no alternative (`head : Vec (S n) a → a` has no `Nil` case).
Neither agreement nor disagreement (two stuck calls) is refused ("cannot
tell whether …"). A variable unified with itself is dropped (axiom K holds).
For `Bool`, the constructors are `True` and `False`. Natural numbers in
their normal form (§7) are split as their zero and successor.

**Split on a literal.** The first problem has a literal pattern `ℓ` (not a
Boolean, not `()`) against a variable `x` of the context, of a type of
infinitely many literals:

$$
\dfrac{\Gamma[x := \ell] \vdash P[x := \ell] \leadsto M_1 \Leftarrow A[x := \ell] \qquad
       \Gamma \vdash P \setminus \{\text{problems that want}\ \ell\ \text{at}\ x\} \leadsto M_0 \Leftarrow A}
      {\Gamma \vdash P \leadsto \texttt{case}\ \mathit{eq}_\ell(x)\ \texttt{of}\ \{\texttt{True} \to M_1;\ \texttt{False} \to M_0\} \Leftarrow A}
\;\textsf{(El-M-SplitLit)}
$$

where `eq_ℓ(x)` is: `x == ℓ` by the `Int` primitive for an `Int`; by the
type's own equality native for a sized integer, `Float` or `Float32`;
`stringCompare x ℓ == 0` for a `String`; `charCode x == n` for a `Char` of
code point `n`. In the `True` branch `x` is known to be `ℓ`. A `()` pattern
always agrees and is dropped. So a match on numbers or strings covers only
with a clause that matches the rest.

**Result split.** The first problem's next pending pattern is a copattern
`.D`, and the goal is a codata type `T ā` (or a metavariable, which is
unified with the codata type the problems' destructors name):

$$
\dfrac{\text{for each destructor}\ D_i : \{\bar{a}\} \to (\mathit{self} :^{g_i} T\,\bar{a}) \to U_i:\quad
       \Gamma \vdash P_{D_i} \leadsto M_i \Leftarrow U_i[\bar{A}/\bar{a},\ \mathit{this}/\mathit{self}]}
      {\Gamma \vdash P \leadsto \mathsf{cocase}\,\{\, D_i \mapsto M_i \,\} \Leftarrow T\,\bar{A}}
\;\textsf{(El-M-Result)}
$$

`P_{D_i}` is the problems whose next pattern is `.Dᵢ`, with it removed; a
problem whose next pattern is not a copattern there is refused ("an argument
where a destructor is observed"). A destructor no problem names is refused
("not every destructor is defined", naming it; `MissingDestructors`, §7.9.4). `this` is the value being
defined, so a later destructor's type may observe an earlier one's result.
The methods' usages are joined as a `case`'s branches are (§11.12.6). With
no problem left and a goal that is a codata type with no destructors, the
tree is the empty `cocase`.

**Absurd and missing cases.** No problem is left:

$$
\dfrac{x :^{q} B \in \Gamma \qquad \text{for every constructor of}\ B,\ \text{§7.8.3 gives}\ \bot\ \text{for}\ x}
      {\Gamma \vdash [\,] \leadsto \texttt{case}\ x\ \texttt{of}\ \{\} \Leftarrow A}
\;\textsf{(El-M-Absurd)}
$$

as Agda's absurd patterns: a case that cannot happen needs no clause
(§7.9.2; noted `Forced` if `x` is erased). If no
variable of the context has such a type, the case is **missing**, and the
program is refused, the missing case reported as the patterns that would
match it ("the patterns do not cover every case — missing: True False").
**[D-11.5]**

**Guards.**

$$
\dfrac{\Gamma \vdash g_1 \leadsto G \Leftarrow \mathsf{Bool} \qquad \Gamma \vdash e_1 \leadsto E \Leftarrow A \qquad
       \Gamma \vdash (\mid g_2 = e_2 \cdots)\ \text{then}\ P_{\mathit{rest}} \leadsto F \Leftarrow A}
      {\Gamma \vdash (\mid g_1 = e_1 \mid g_2 = e_2 \cdots)\ \text{then}\ P_{\mathit{rest}} \leadsto \texttt{case}\ G\ \texttt{of}\ \{\texttt{True} \to E;\ \texttt{False} \to F\} \Leftarrow A}
\;\textsf{(El-M-Guard)}
$$

$$
\dfrac{\Gamma \vdash g \leadsto G \Leftarrow \mathsf{Bool} \qquad G \equiv \texttt{True} \qquad \Gamma \vdash e \leadsto E \Leftarrow A}
      {\Gamma \vdash (\mid g = e \cdots)\ \text{then}\ P_{\mathit{rest}} \leadsto E \Leftarrow A}
\;\textsf{(El-M-Otherwise)}
\qquad
\dfrac{\Gamma \vdash P_{\mathit{rest}} \leadsto M \Leftarrow A}
      {\Gamma \vdash (\,)\ \text{then}\ P_{\mathit{rest}} \leadsto M \Leftarrow A}
\;\textsf{(El-M-NoGuard)}
$$

When no guard holds, the next problems are tried, `P_rest`, in the context
the winning clause's patterns established (the same split). A guard whose
Core is convertible with `True` — the prelude's `otherwise`, which is
`True`, or `True` itself — ends the chain: nothing after it is elaborated,
and the problems after the clause are not tried there. The guards of a
`case` alternative are the same, written with `->`.

**Impossible.**

$$
\dfrac{\text{the first problem's right-hand side is}\ \texttt{impossible} \qquad \Gamma \vdash [\,] \leadsto M \Leftarrow A\ \text{by El-M-Absurd}}
      {\Gamma \vdash [\,\langle \emptyset \mid E \rangle \Rightarrow \texttt{impossible},\ \ldots\,] \leadsto M \Leftarrow A}
\;\textsf{(El-M-Impossible)}
$$

A clause `impossible` that wins where no variable's type is absurd is
refused ("not impossible: some values match these patterns").

### 11.12.4 Matching against a variable not yet split

A constructor pattern against a target that is neither a known constructor
nor a variable of the context (a stuck term) is refused ("cannot match on
…"). A dot pattern is never split on. An implicit argument `{p}` is matched
like any argument; matching a constructor against an erased argument is
allowed where the type forces its constructor, and the `case` is then marked
forced (`Note::Forced`): nothing is looked at at run time (§12).

### 11.12.5 `otherwise`

`otherwise` is the prelude's definition `otherwise : Bool; otherwise = True`
(`lib/Std/src/Bool.idl`), not a keyword. As a guard it holds by
El-M-Otherwise, because its Core is convertible with `True`. A program may
bind its own `otherwise`; a guard `| otherwise` then tests that binding, and
binding the name where the prelude's is in scope is warned about (the
renamer's `ShadowsOtherwise`). El-D-GuardsWhere treats `otherwise` as
always holding only when the `where` block does not bind it.

### 11.12.6 Usage

A variable split on is used once, as a scrutinee is (§8); the names a clause
binds are its targets' other names. The usages of the alternatives of a
split, of the branches of a guard, and of the methods of a result split are
**joined** (§8: each count the larger), not added; where a count involves a
grade still being worked out, the join is a grade metavariable settled with
it (§11.5.5). An absurd alternative contributes nothing.

### 11.12.7 Coverage and reachability

After the tree is built:

* each missing case is refused (El-M-Absurd);
* a clause that no branch reached, whose right-hand side is not
  `impossible`, is **reported as a warning**: "unreachable" if some clause
  before it won where it was still in the running ("the cases before this
  one cover everything it matches"), and "impossible" if none did (no value
  matches it: write `impossible` instead);
* nothing is reported about coverage when an error was reported in the
  match (a clause set aside, a stuck split), since the missing cases would be
  the ones the error hid.

A refutable binder (§11.3.7) is a `case` of one clause, and so refused when
it does not cover.

## 11.13 Views and `with`

`f p̄ with e` followed by a block of equations (§4, docs/VIEWS.md) matches on
`e` too. Under `with`s nested `d` deep (at most 4), an equation is either `f
q̄ | r₁ | … | r_d = …` (its own patterns for `f`'s arguments, then one
pattern per `with`) or `... | r = …` (the equation above's patterns again,
renamed afresh, then the pattern for this `with`'s value). The renamer makes
each equation under a `with` a clause whose patterns are its own and then
the one for `e` (`hir::Rhs::With`).

$$
\dfrac{\begin{array}{c}
\text{the clause}\ \bar{p}\ \texttt{with}\ e\ \overline{\mathit{cls}}\ \text{has won, its patterns' targets}\ \bar{t} \qquad
\Gamma\theta \vdash e \leadsto W \Rightarrow B \\
\text{if}\ e\ \text{is a variable}\ y\ \text{of}\ \Gamma:\ w = y,\ A' = A;\quad \text{otherwise}\ w\ \text{fresh},\ A' = A[w/W]\ \text{(abstraction)} \\
\Gamma\theta, (w :^{q} B) \vdash [\,\langle \emptyset \mid \bar{q}_j /? \bar{t},\ r_j /? w \rangle \Rightarrow \mathit{rhs}_j\,]_{j} \leadsto M \Leftarrow A'
\end{array}}
{\Gamma\theta \vdash \bar{p}\ \texttt{with}\ e\ \overline{\mathit{cls}} \leadsto \texttt{let}\ w = W\ \texttt{in}\ M \Leftarrow A}
\;\textsf{(El-M-With)}
$$

* `e` is synthesised where the names `p̄` bind are in scope.
* A variable, `with b`, is matched **where it is**, so what the equations
  learn of it, everything that mentions it learns: the goal and the types of
  the other variables.
* Anything else becomes a new variable `w`, and the goal has `w` wherever it
  had `e` (Agda's abstraction): `decide n with isZero n`, at goal `Dec
  (isZero n)`, gives `Dec True` and `Dec False` in its two equations. Only
  the goal is abstracted, not the types of the variables before it.
* Each equation's own patterns are matched against the targets the winning
  clause's patterns were matched against (an implicit `{p}` against an
  implicit pattern of the equation above's, which it may leave out); a dot
  pattern, `half .(double k) | Even k`, says what matching `w` taught.
* The equations are matched as a definition's of their own: they **cover
  `e`'s cases among themselves**, a case none of them matches is missing
  (reported with all the patterns it would take, `missing: _ False`) even if
  an equation after `f p̄` would have matched it, and none falls through to
  the equations after.
* Their right-hand sides are anything an equation's is: `= e`, guards (after
  the `| r` patterns, told apart by counting), `where`, `impossible`, or a
  `with` of their own.
* `e` is a scrutinee: what it uses it uses as often as the equations use
  what it matched (§8).

**Example.** With `Even : (k : Nat) → Parity (double k)`, matching `Even k`
against `w : Parity n` defines `n` as `double k`, in the goal and every
other variable's type: that is what makes `parity` a view.

## 11.14 `@match_pattern`

A definition whose signature is marked `@match_pattern` (§4) may be named in
a pattern, alone (`two`) or applied to patterns for its explicit arguments
(`succ2 n`, `M.two`). A lower-case name in a pattern means such a definition
where that is what the name means in scope, and is a new variable otherwise:
a local variable of the same name hides the definition (Lean's rule).

Before a definition's equations, a `case`'s alternatives or a `with`'s
equations are matched, each pattern naming one is **unfolded**
(`unfold_match_patterns`):

$$
\dfrac{f : \{\bar{z}\} \to (x_1 : A_1) \to \cdots \to (x_n : A_n) \to B \qquad
       f\ \bar{z}\ x_1 \cdots x_n \equiv v \qquad
       v \in \mathcal{P}(x_1, \ldots, x_n) \qquad
       \text{each}\ x_i\ \text{at most once in}\ v,\ \text{and in}\ v\ \text{if}\ p_i \neq \_}
      {f\ p_1 \cdots p_n \;\mapsto\; v[p_1/x_1, \ldots, p_n/x_n]}
\;\textsf{(El-MatchPattern)}
$$

where `v` is `f`'s value applied to fresh variables, normalised, and
`𝒫(x̄)` is the terms made of constructors (their parameters skipped, as a
pattern skips them), literals and the variables `x̄`. Across packages, the
value is the transparent definition's body the interface carries. The
result is an ordinary pattern, checked and counted for coverage as if
written out: `name two` is `name (S (S Z))`.

A definition that unfolds to something else (`bump n = n + 1`), one that
drops an argument the pattern gives (`first x y = x` matched as `first x
y`), and a pattern with the wrong number of arguments are refused, and the
clause is set aside. A `@match_pattern` definition is otherwise an ordinary
definition, usable in expressions.

A macro call in a pattern, `plusTwo!(n)`, is replaced by what it writes
before any of this (§13).

## 11.15 Sequences and arrays

### 11.15.1 Sequence literals

The renamer takes a sequence literal apart: `#[a, b, c]` is
`cons(a, cons(b, cons(c, nil)))`, with `nil` and `cons` left for the checker
to choose (`SeqNil`, `SeqCons`). A data type declared with `@seq(nil = N,
cons = C)` names them: `N` must be one of its constructors with no fields
and `C` one with two (an element and the rest), else the declaration is
refused (`declare_seq`). The prelude's `List` is declared so.

$$
\dfrac{D\ \text{has}\ \texttt{@seq(nil = N, cons = C)} \qquad \Gamma \vdash N \leadsto M \Leftarrow D\,\bar{u}}
      {\Gamma \vdash \texttt{\#[]} \leadsto M \Leftarrow D\,\bar{u}}
\;\textsf{(El-Seq-Nil)}
$$

$$
\dfrac{D\ \text{has}\ \texttt{@seq(nil = N, cons = C)} \qquad
       \Gamma \vdash C : A_C \rhd C' : (x : E) \to (y : R) \to B \qquad
       \Gamma \vdash B \doteq D\,\bar{u}\ \text{(if}\ B\ \text{does not depend on}\ x, y) \qquad
       \Gamma \vdash C'\ a\ \texttt{\#[}\ldots\texttt{]} \leadsto M \Leftarrow D\,\bar{u}\ \text{by El-App}}
      {\Gamma \vdash \texttt{\#[}a, \ldots\texttt{]} \leadsto M \Leftarrow D\,\bar{u}}
\;\textsf{(El-Seq-Cons)}
$$

`cons`'s result is unified with the type wanted *before* its arguments are
checked, so that each element is checked against what it must be, and the
rest against `cons`'s second field: the same type again, so the same
constructors. So an indexed family gets its length for nothing: with
`@seq(nil = Nil, cons = Cons)` on `Vec`, `#[1, 2] : Vec (S (S Z)) Int`, and
`#[1, 2, 3]` at `Vec (S (S Z)) Int` is refused.

$$
\dfrac{D\,\bar{u}\ \text{has no}\ \texttt{@seq} \qquad \text{a hint gives}\ \texttt{Sequence}\ (D\,\bar{u}) \qquad
       \Gamma \vdash \texttt{fromList}\ \{D\,\bar{u}\}\ @\{\mathit{search}\}\ \texttt{\#[}\bar{a}\texttt{]}_{\mathsf{List}} \leadsto M \Leftarrow D\,\bar{u}}
      {\Gamma \vdash \texttt{\#[}\bar{a}\texttt{]} \leadsto M \Leftarrow D\,\bar{u}}
\;\textsf{(El-Seq-Through)}
$$

A type with no constructors for a literal to name, as Std's `Vector`, may
have an instance of the prelude's `Sequence t` (with an associated type
`Element`): the literal is `fromList` of the `List` it would otherwise be.
The instance is searched for at once, before the elements are checked — even
if `t`'s own arguments are not known yet, when exactly one hint could give
it by its head (`auto_argument_by_head`) — so that `Element` says what the
elements must be. Such a literal is no pattern.

$$
\dfrac{\Gamma \vdash \texttt{\#[}\bar{a}\texttt{]} \leadsto M \Leftarrow \mathsf{List}\,?\alpha}
      {\Gamma \vdash \texttt{\#[}\bar{a}\texttt{]} \leadsto M \Rightarrow \mathsf{List}\,?\alpha}
\;\textsf{(El-Seq-Default)}
$$

With nothing to say which type — synthesised, or checked against an
unsolved metavariable — a literal is a `List`. Checked against a type that
is neither, it is refused ("not a sequence"). Layout is suspended inside the
brackets (§3).

**Patterns.** `#[]` and `#[p, q, …]` are patterns of exactly that many
elements, taken apart with the `@seq` constructors of the type matched
against (a `List` if nothing says, `seq_pattern_ctors`): `#[p, q]` is `C p
(C q N)`. A type read through `Sequence` has no sequence patterns.

### 11.15.2 Array literals

`#[a; b; c]`, `#[x;]` and `#[;]` are always an `Array`, whatever is wanted:

$$
\dfrac{E = \begin{cases} T & \text{if checked against}\ \mathsf{Array}\ T\\ \mathit{fresh}(\Gamma, \mathsf{Type}) & \text{otherwise}\end{cases} \qquad
       \Gamma \vdash a_i \leadsto M_i \Leftarrow E\ \ (\text{each}\ i)}
      {\Gamma \vdash \texttt{\#[}a_1; \ldots; a_n\texttt{]} \leadsto \mathsf{arrayFromList}\ E\ (M_1 :: \cdots :: M_n :: \mathsf{Nil}) \Rightarrow \mathsf{Array}\ E}
\;\textsf{(El-Array)}
$$

(and checked against anything else, by El-Sub). Array patterns are not
supported: the parser refuses `#[x;]` in a pattern.

## 11.16 Literals

### 11.16.1 Literals that describe themselves

$$
\dfrac{\ell\ \text{a literal}}{\Gamma \vdash \ell \leadsto \ell \Rightarrow \tau(\ell)}
\;\textsf{(El-Lit)}
$$

where `τ` gives `Int` for an integer, `Float` for a number with a point,
`String`, `Char`, `Bool` (`True`, `False`) and `Unit` (`()`). A string with
holes is El-D-Interp's.

### 11.16.2 Numbers read at the type wanted

A numeric literal is read at the type it is checked against
(`literals.rs`):

$$
\dfrac{B\ \text{a primitive numeric type} \qquad \ell\ \text{reads as}\ B \qquad \mathit{read}_B(\ell) = \ell'}
      {\Gamma \vdash \ell \leadsto \ell' \Leftarrow B}
\;\textsf{(El-Num-Prim)}
$$

An integer reads as any integer type (`Int`, `Int8` … `UInt64`, §2), a
number with a point as `Float` or `Float32`. An integer that does not fit
its type is refused ("300 does not fit in a UInt8"); `Float32` rounds.

$$
\dfrac{A\ \text{a type variable (a variable of}\ \Gamma\ \text{applied to nothing)} \qquad
       \Gamma \vdash \texttt{fromInt} : A_f \rhd F : \mathsf{Int} \to A' \qquad \Gamma \vdash A' \doteq A}
      {\Gamma \vdash n \leadsto F\ n \Leftarrow A}
\;\textsf{(El-Num-Var)}
$$

At a type variable, an integer is `fromInt n` through the variable's
`Integer` instance, found by search as any auto argument (a number with a
point: `fromFloat x` through `Floating`). So `factorial : {n : Type} →
Integer n ⇒ n → n ! Div` may say `0` and `1`.

$$
\dfrac{A = D\,\bar{u}\ \text{not primitive} \qquad \text{a hint gives}\ \texttt{Integer}\ (D\ldots) \qquad n \ge 0 \qquad
       \Gamma \vdash \texttt{fromInt} : A_f \rhd F : \mathsf{Int} \to A' \qquad \Gamma \vdash A' \doteq A}
      {\Gamma \vdash n \leadsto F\ n \Leftarrow A}
\;\textsf{(El-Num-Inst)}
$$

At a type of a program's own with an `Integer` instance (Std's `Nat`), the
same: `n + 1` at `Nat` is `n + fromInt 1`, which computes to `S n` in a
type. A negative integer there is refused: such a type is a count. At a
type with no instance, `5 : List Int`, the literal is refused by El-Sub (a
mismatch with `Int`).

### 11.16.3 Literals put off

$$
\dfrac{A\ \text{stuck on an unsolved metavariable} \qquad ?\lambda\ \text{a fresh placeholder}}
      {\Gamma \vdash \ell \leadsto\ ?\lambda \Leftarrow A \quad \text{(put off)}}
\;\textsf{(El-Num-Defer)}
$$

A numeric literal checked against a type not yet known waits, and is read by
one of the rules above once its type is known: after the application it is
in, or at the end of the definition (§11.6.6). In `1 + x`, the `1` waits
for `x` to say what `+` is at.

$$
\dfrac{\text{at the end of the definition,}\ A\ \text{is still an unsolved metavariable} \qquad \Gamma \vdash A \doteq \tau(\ell)}
      {?\lambda := \ell}
\;\textsf{(El-Num-Default)}
$$

A literal whose type nothing determines is read at its default, `Int` for
an integer and `Float` for a number with a point, and this is done before a
search waiting on that type is given up on (`settle_free_literals`): `hash
5` finds `Hash Int`. A numeric literal synthesised (El-Lit) has its default
type at once.

### 11.16.4 Grades

A numeral checked against `Grade` is a grade (El-Grade-Num); a negative
one, or one too large for a grade, is refused.

## 11.17 Overloaded names

A module's own top-level names and what its `use`s bring are one layer, and
a clash there is an **overload** (§5): the renamer keeps every meaning the
name may have where it is written, and elaboration chooses the one whose
type fits (`overloads.rs`, after Idris). A field read off several records
(§11.9.3) is one too.

A term **headed** by such a name — the name alone, or applied, `size (Just
5)` — is elaborated once for each meaning, as a trial that is rolled back,
against the type wanted if there is one (in checking mode, unless the type
wanted is an implicit or auto function, which El-ImpLam first binds):

$$
\dfrac{\{\,u \mid \text{elaborating}\ e\ \text{with its head meaning}\ u\ \text{(against}\ A)\ \text{reports no error}\,\} = \{u_0\} \qquad
       \Gamma \vdash e[u_0] \leadsto M \Leftarrow A}
      {\Gamma \vdash e \leadsto M \Leftarrow A}
\;\textsf{(El-Overload)}
$$

and the same in synthesis. **None** fitting is refused, listing the
meanings. **Several** fitting puts the term off: a placeholder stands for
it, of the type wanted or a fresh metavariable, which the rest of the
definition goes on to constrain, and at the end of the definition
(§11.6.6) the term is tried again against what is now known; one fitting is
chosen, none or several refused ("ambiguous", with how to write the one
meant).

Names whose choices depend on each other are chosen together: the trial of
`size (Just 5)` with one `size` elaborates `Just 5`, trying each `Just`
against what that `size` takes. A constructor in a pattern is chosen by the
type of what it is matched against.

Because a placeholder uses no variable and has no effects, which the term it
stands for may, a top-level definition in which a term was put off and then
chosen is **elaborated again from its start**, each name meaning what was
chosen for it, and that elaboration is the one that counts (`checked_again`).
Each round chooses more names than the last, so this ends.

## 11.18 Definitions, `let` and the program

### 11.18.1 Bind groups

A `let` block's declarations, and a module's, are one recursive scope (§5),
split by the SCC pass into **bind groups** in dependency order: a single
definition that does not mention itself (non-recursive), or a strongly
connected set (recursive). So the lines of one `let` may mention each other
in any order, and a line's own name is itself: `let x = x + 1` is a
recursion, not a rebinding.

$$
\dfrac{\Gamma \vdash e \leadsto M \Rightarrow A\ \ \text{(or}\ \Leftarrow A\ \text{for}\ x : T,\ \Gamma \vdash T \leadsto A\ \mathsf{type},\ \text{by El-Sig-Bind)} \qquad
       \Gamma, x := M : A \vdash b \leadsto N \Leftarrow B}
      {\Gamma \vdash \texttt{let}\ x\ (: T)? = e\ \texttt{in}\ b \leadsto \texttt{let}\ x = M\ \texttt{in}\ N \Leftarrow B}
\;\textsf{(El-Let)}
$$

and the same with `⇒`, where then the body's type `B` may not mention a
variable bound in the `let` that has no value at type level (`leave_type`).
A non-recursive binding with no signature has its type synthesised, with no
generalisation; a signature is generalised (§11.5.4). Several groups nest
in dependency order.

$$
\dfrac{\text{each}\ x_i\ \text{has a signature}\ T_i \qquad \Gamma \vdash T_i \leadsto A_i\ \mathsf{type} \qquad
       \Gamma, \overline{x_i : A_i} \vdash e_i \leadsto M_i \Leftarrow_{\mathit{sig}} A_i}
      {\text{the recursive group}\ \{x_i = e_i\}\ \text{declares the constants}\ x_i : A_i\ \text{with bodies}\ M_i}
\;\textsf{(El-LetRec)}
$$

A recursive binding **must have a signature** ("the recursive binding x
needs a type signature"). A recursive group is checked for termination (§7:
size change, productivity, `@terminating`, `Div`); it is a set of global
constants (§6), which unfold where §7 says they are transparent. A recursive
group inside another definition is lifted to such constants applied to the
variables around them (`around.rs`).

### 11.18.2 Top-level definitions

A top-level definition is a bind group of the module elaborated as El-Let
and El-LetRec say, in the order of §11.2.6, each settled before the next
(§11.6.6). A non-recursive top-level `x = e` whose computation has effects
`ε` is allowed only for the effects the runtime handles (`Eff`, §9); its
uses have `ε`.

### 11.18.3 `let` lines

`let x = 1; y = True in y` and the laid-out form are one block (§3). A
signature may stand on a line of its own before its equations, as at the top
level. A pattern line splits the block (El-D-LetPat); `_ = e` is a binding
nothing names (El-D-LetWild), the way one effect follows another; `let [x] =
e` is El-LetBox and takes a single binding.

### 11.18.4 The program's expression

The root module's trailing expression, if it has one, is elaborated in
synthesis mode after every definition, as a definition of its own (settled,
and elaborated again if it chose an overload), with the effects the runtime
handles allowed (§9). Its value is what the program answers (§12). A root
module that is nothing but `let ds in e` is taken as the declarations `ds`
and the expression `e`.

### 11.18.5 `main`

$$
\dfrac{\texttt{main} : A \qquad \Gamma \vdash A \doteq (x :^{r}_{\mathit{ex}} \mathsf{Unit}) \to \mathsf{Unit} ! \varepsilon \qquad \varepsilon \subseteq \texttt{Eff}}
      {\texttt{main}\ \text{is a program's entry}}
\;\textsf{(El-Main)}
$$

A top-level `main` of the root module must take `()` and give `()`, with at
most the effects the runtime handles (the prelude's row `Eff`, §9.13), at any
grade of its argument; anything else is refused ("main has the wrong
type"). The program runs `main ()` (§12).

## 11.19 Holes, goals and deferred type errors

### 11.19.1 Holes

`_` asks the checker to work a term out: it is a fresh metavariable.

$$
\dfrac{N = \mathit{fresh}(\Gamma, A)}{\Gamma \vdash \_ \leadsto N \Leftarrow A}
\;\textsf{(El-Hole-Chk)}
\qquad
\dfrac{A = \mathit{fresh}(\Gamma, \mathsf{Type}_?) \qquad N = \mathit{fresh}(\Gamma, A)}{\Gamma \vdash \_ \leadsto N \Rightarrow A}
\;\textsf{(El-Hole-Inf)}
$$

A hole that unification solves is **reported as a warning** with its type
and solution ("found hole: `_ : Type = Int`"); one nothing solves is
refused ("unsolved hole: `_ : Int`, and nothing determines it"). A solution
may be a function (`_ : Int → Type = \n → Int`). Holes work in types too.

### 11.19.2 Goals (built)

`?name` is a **goal**: a part of the program not written yet.

$$
\dfrac{}{\Gamma \vdash\ ?n \leadsto \mathsf{goal}\langle n\rangle \Leftarrow A}
\;\textsf{(El-Goal)}
\qquad
\dfrac{A = \mathit{fresh}(\Gamma, \mathsf{Type}_?)}{\Gamma \vdash\ ?n \leadsto \mathsf{goal}\langle n\rangle \Rightarrow A}
\;\textsf{(El-Goal-Inf)}
$$

A goal checks as any term of its type would: it is reported with its type
and the definition's variables in scope, each with its type and grade, and
the rest of the program checks around it. What a goal will use is not known,
so no variable is held to its grade over a definition that has a goal (its
usage is "unknown", §8). Its Core is `goal⟨n⟩`
(`Runtime(Note::Goal(n), Error)`).

What is reported is an **error**: a package with a goal anywhere in it does
not compile, in any profile, and neither does a package that depends on it.
A goal may stand for an erased proof, which is never run: a program with one
would not stop at it, but run on a proof of something false.

An interactive session (the REPL, a notebook) is where a goal is worked on.
There, in what is entered and in the package the session is inside, though
not in what that package depends on, the same report is a **warning**, and
the definition is kept. An entry that reaches the goal writes `reached the
goal ?n` on standard error and exits with status 1 (§12.4.7).
**[D-11.6] [D-11.7] [D-11.9]**

### 11.19.3 The decided design (not built)

The following was decided by Chris on 2026-12-24 (Claude Doc *Typed holes
and deferred type errors in Idyll*, Decisions) and is **not built** in
either compiler. It is normative for this specification, and every
implementation is at variance with it until built.

1. **Goal names.** A bare `?` is a goal, named after its definition, as
   Idris names them (`?zipWith_rhs`, then `?zipWith_rhs_2`). Goal names are
   per definition: two goals of one name in one definition are one goal,
   filled together. **[D-11.8]**
2. **Goals in types are rigid.** A goal in a type is an unknown that is
   equal only to itself (a fresh opaque constant of the goal's type), not a
   term that unifies with anything: `x : ?t; x = 3` followed by `y : Bool; y
   = x` is a type mismatch. A goal is the same constant wherever it occurs
   in one definition. **[D-11.6]**
3. **A goal's note carries its type**, so that a goal may stand anywhere,
   inside an expression as well as as a whole right-hand side, and lower.
   Reaching a goal aborts the whole program — in any thread — with `reached
   the goal ?n at file:line:col` and exit status 1, through an abort no
   handler can catch, not the prelude's effects. **[D-11.7]**
4. **Provisional definitions.** A definition that rests on a goal, or on a
   deferred error, directly or through what it calls, is provisional; a
   recursive call whose decreasing argument is a goal is warned about and
   makes the definition provisional; a provisional definition is not
   unfolded while checking types. Release builds (`--release`, any release
   profile) refuse goals, deferred errors and provisional definitions
   reachable from `main` or an export; `idyll test` runs with them only under
   `--defer`. Until this is built, every build refuses every goal
   (§11.19.2). **[D-11.9]**
5. **Deferred type errors.** Deferral is off by default everywhere, the
   REPL included, and is turned on by `--defer`, by `defer = true` in a debug
   profile, or by `@defer` on a module; only the package being built defers.
   With it on, an error that is *deferrable* is reported as a warning, and the
   ill-typed term is elaborated to a runtime abort that says the original
   error (`Runtime(Note::Deferred{message, place, ty}, Error)`), evaluated
   when the enclosing expression runs. Deferrable: a mismatch, "not a
   function", a wrong binder, in a term the program runs; no, ambiguous or
   unknown instance; no or ambiguous meaning of an overloaded name; an
   unknown record; an unsolved `_` (treated as a goal); and, each under a
   switch of its own and all three on under `--defer`, a name not in scope
   and missing cases. Never deferrable: any error in a type, signature,
   index, grade or universe; any error in a term at grade 0; usage and
   linearity errors; effect errors; compact regions; termination and
   productivity; declarations (positivity, coherence, data, handlers,
   natives, exports, `main`'s type); syntax errors. An expression typed at
   the REPL's prompt is not deferred. **[D-11.9]**

## 11.20 Elsewhere

* **Thunks** (`Std.Thunk`): the delay and force the checker inserts where a
  `Thunk a` and an `a` meet are §10's; they enter elaboration in El-Sub and
  El-App (§11.4.10, §11.4.7) and in a `case` on a thunk.
* **Handlers** (`handle e with …`) and effect rows are elaborated as §9
  says.
* **Derives** and macros: §13.
* **Natives** (`@native`): §7, §14.

## Sources

Rust compiler: `compiler/idyllic-parser/src/lib.rs` (`interpolation`,
`trait_decl`, `trait_parts`, `instance_parts`, `record_parts`, `observing`,
`lambda_of`, `let_lines`, `guard_chain`, `with_where`, `with_rhs`, `section`,
`tuple_term`, `constrained`, the `if` and `case` parsers),
`compiler/idyllic-parser/src/fixity.rs`, `compiler/idyllic-ast/src/lib.rs`,
`compiler/idyllic-rename/src/lib.rs` (`record_built`, `record_pattern`,
`projection`, `update`, `rename_def_body`, `rename_match`,
`scope_quantified`, `signature`, the `#display`/`#debug`/`#append` names),
`compiler/idyllic-hir/src/lib.rs`, `compiler/idyllic-typecheck/src/elab.rs`
(`infer`, `check`, `insert`, `insert_implicit`, `insert_autos`, `apply_to`,
`generalise`, `check_against_sig`, `settle_grade`, `join_usage`,
`postpone`, `stuck_within`, `elab_hole`, `elab_goal`),
`auto.rs`, `overloads.rs`, `literals.rs`, `sequences.rs`, `natives.rs`
(`array_literal`), `matching.rs`, `match_patterns.rs`, `unify.rs`, `nats.rs`,
`thunks.rs`, `unwritten.rs`, `follow.rs`, `instance_names.rs`, `lib.rs`
(`check_module_as`, `check_main`, `world`), `compiler/idyllic-lexer/src/token.rs`.

IdyllBoot: `IdyllBoot/src/Elab.idl` (a port of the above: `elabGoal`,
`autoDepth`, the `OrphanInstance`, `OverlappingInstances`, `NoInstance`,
`AmbiguousInstance`, `MissingCases`, `UnreachableClause`, `NotImpossible`
kinds, `seqThrough`, `settleFreeLiterals`), checked against the Rust compiler
by `compiler/idyllic/tests/boot.rs`; read only where a divergence names it.

Library: `lib/Std/src/Function.idl` (`|>`, `<|`, `>>`, `<<`), `lib/Std/src/Bool.idl`
(`otherwise`), `lib/Std/src/Prelude.idl`.

Docs: TUTORIAL.md (*Functions*, *Operators*, *Implicit arguments*, *Auto
arguments*, *Traits*, *Let bindings*, *Tuples*, *Records*, *Arrays*,
*Pattern matching*, *Sequences*, *Views and `with`*, *`@match_pattern`*,
*Codata and copatterns*, *Literals at a type variable*, *Inference and
holes*), docs/CODATA.md, docs/CODATA-PORT.md, docs/VIEWS.md, docs/ELAB.md,
docs/STYLE.md, and the Claude Doc *Typed holes and deferred type errors in
Idyll* (decisions of 2026-12-24). Behaviour was confirmed with the built
driver on the programs of `spec/conformance/11-elaboration/`.
