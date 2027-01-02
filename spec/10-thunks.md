# 10. `Thunk`, delay and force

**Status: draft.** What forcing a thunk computes, and when, is defined by
§12.4.5; §10.5 is an informative summary of it.

Idyll evaluates an argument before the call it is given to (§12). A
**thunk** puts a value off until it is first asked for, then keeps it.
`Std.Thunk` provides the type and its operations (§10.1); the checker puts
`delay` and `force` in where the types differ by a thunk alone, as Idris
does with `Lazy` (§10.3).

## 10.1 `Std.Thunk`

`Std.Thunk` declares (exact text in `lib/Std/src/Thunk.idl`):

```idris
@native  Thunk : Type -> Type
@native  delay : {a : Type} -> (() -> a) -> Thunk a
@native  force : {a : Type} -> (t : [1] Thunk a) -> a
@native  fix   : {a : Type} -> (Thunk a -> a) -> Thunk a ! Div

ready : {a : Type} -> a -> Thunk a
ready x = delay (\u -> x)

map : {a b : Type} -> (a -> b) -> Thunk a -> Thunk b
map f t = delay (\u -> f (force t))
```

- `delay f` is a thunk of `f ()`. `f`'s type is `() -> a` with no row: what
  is put off is **pure**, since whether an effect happened once or twice
  would otherwise depend on who looked first. `f`'s binder (the `()`) is of
  grade ω, and `f` itself is taken at ω: a thunk is shared, so a function it
  holds may be called on any reader's behalf, and by G-App everything `f`
  captures is used ω times. Nothing linear is captured.
- `force t` gives what `t` holds. It takes the thunk at grade `1`.
- `fix f` is a thunk of what `f` gives, given that thunk itself: a knot
  tied through it. Forcing the thunk inside `f` before `f` has given
  anything goes round for ever, so `fix` has `Div` (§9.11).

### 10.1.1 Typing properties of `Thunk`

- **Covariance.** `Thunk` holds its parameter and is never changed in
  place, so it is covariant in it (Sub-Data, §7.6; §8.9): `Thunk ((x : [1] Int) -> Int)`
  fits where `Thunk (Int -> Int)` is wanted.
- **Linearity.** `Lin(Thunk A)` iff `Lin(A)` (G-LinArg, §8.10.1): a thunk of
  a linear type is linear itself, as an array of one is; it is forced at
  most once (G-LinUse), so nothing linear is ever handed out twice. Such a
  thunk can be made only by `delay` of a function that makes the linear
  value afresh.
- **Compact regions.** A thunk holds a function, so no compact region holds
  one (`Std.Compact`, §11): `make (delay ..)` is refused ("a thunk").
- **Termination.** For the productivity check of §7.10 (codata, §7.11), `delay (\u -> M)` is
  taken as a `cocase` with one destructor whose method is `M`, and `force
  t` as that destructor observing `t`: a call put off inside `delay` is
  guarded. `nats n = Cons n (nats (n + 1))` at `Stream`'s `Thunk` field
  needs nothing said of its recursion; `bad = delay (\u -> force bad)` is
  refused ("may not terminate").

## 10.2 The thunk of a type

Write `thunk(A) = B` when `A`, with its definitions unfolded as far as
needed to see its head (weak head normal form, §6.6), is the native `Thunk`
applied to exactly one argument `B`; and `thunk(A) = ⊥` otherwise. A type
is **known** when its weak head is neither an unsolved metavariable nor an
error.

## 10.3 Automatic delay and force

The insertions below are part of elaboration (§11). Writing `delay (\u ->
e)` and `force t` by hand means the same, and a term of type `Thunk A`
where a `Thunk A` is wanted is left alone.

Elaboration of a term `e` against an expected type `T` in checking mode,
when no more specific checking rule applies (the mode switch, El-Sub,
§11.4.10), first synthesises `Γ ⊢ e ⇝ M ⇒ A`
with its usage `Γ_e` and effects `ε_e`, inserts implicit arguments, and
then applies at most one of the following before the subsumption check
`A′ ≤ T`.

$$
\dfrac{\begin{array}{c}\Gamma \vdash e \rightsquigarrow M \Rightarrow A \qquad A, T \text{ known} \qquad \mathrm{thunk}(T) = B \qquad \mathrm{thunk}(A) = \bot \qquad \varepsilon_e = \{\} \\ \Gamma \vdash \mathsf{Thunk}\,A \le T\end{array}}
      {\Gamma \vdash e \rightsquigarrow \mathsf{delay}\,\{A\}\,(\lambda\_.\,M) \Leftarrow T \quad\text{with usage } \omega\cdot\Gamma_e}
\;\textsf{(El-Delay)}
$$

$$
\dfrac{\Gamma \vdash e \rightsquigarrow M \Rightarrow A \qquad A, T \text{ known} \qquad \mathrm{thunk}(T) = \bot \qquad \mathrm{thunk}(A) = B \qquad \Gamma \vdash B \le T}
      {\Gamma \vdash e \rightsquigarrow \mathsf{force}\,\{B\}\,M \Leftarrow T \quad\text{with usage } \Gamma_e}
\;\textsf{(El-Force)}
$$

In El-Delay the lambda's binder is of grade `0` (it is never looked at) and
its type `()`; `M` is moved under it. The usage of what is put off is
scaled by ω, as an argument given for an unrestricted parameter is: so a
variable of grade `1` cannot be put off ("x has grade 1, but is used an
unrestricted number of times"). If `ε_e` is not empty, El-Delay does not
apply, and the subsumption check fails as it would without it (a type
mismatch): an effectful computation is never put off.

Two further places force a thunk whose type is known:

$$
\dfrac{\Gamma \vdash f \rightsquigarrow M \Rightarrow A \qquad \mathrm{thunk}(A) = B \qquad B \text{ is a function type (after implicit insertion)}}
      {\Gamma \vdash f\,a \rightsquigarrow (\mathsf{force}\,\{B\}\,M)\,N}
\;\textsf{(El-ForceApp)}
$$

$$
\dfrac{\Gamma \vdash s \rightsquigarrow M \Rightarrow A \qquad \mathrm{thunk}(A) = B}
      {\Gamma \vdash \mathsf{case}\ s\ \mathsf{of}\ \ldots \rightsquigarrow \mathsf{case}\ (\mathsf{force}\,\{B\}\,M)\ \mathsf{of}\ \ldots}
\;\textsf{(El-ForceCase)}
$$

A thunk of a function that is applied is forced first (El-ForceApp, in
El-App of §11.4.7), and so
is a thunk of data that is matched, by `case`, equations or any other form
of §11 that elaborates to a match (El-ForceCase; §11.12).

### 10.3.1 What is not converted

- **One level only.** At most one `delay` or `force` is inserted per check:
  a term of type `A` is not accepted where `Thunk (Thunk A)` is wanted (the
  delayed term is a `Thunk A`, which does not fit), nor a `Thunk (Thunk A)`
  where an `A` is.
- **Only where both types are known.** A type still to be worked out is
  solved as it always was, with no thunk inserted: if the expected type
  reaches a metavariable of the term's own type first (a polymorphic
  function's result, a trait method), that metavariable is solved to
  `Thunk A` and nothing is put off **[D-10.1]**.
- **Only in checking mode, at the subsumption step.** A term whose type is
  synthesised with nothing expected (the function of an application other
  than by El-ForceApp, an operand whose type is inferred) is not converted.
- Nothing else is converted: there is no coercion through data types
  (`List A` is not a `List (Thunk A)`) or function types.

**Examples.**

```idris
use Std.Thunk (Thunk)

data Stream a = Cons a (Thunk (Stream a))

nats : Int -> Stream Int
nats n = Cons n (nats (n + 1))          -- nats (n + 1) is put off (El-Delay)

tail : Stream a -> Stream a
tail (Cons x rest) = rest               -- rest is forced (El-Force)

myAnd : Bool -> Thunk Bool -> Bool
myAnd a b
  | a = force b                         -- written by hand: the same
  | otherwise = False

twice : Thunk (Int -> Int) -> Int
twice f = f (f 1)                       -- f is forced to be applied (El-ForceApp)
```

## 10.4 Knots

A definition that refers to itself is worked out again wherever it is used
(§12), so a structure that looks back at itself is tied through a thunk
with `fix`, which hands the thunk to what makes it, and each part is made
once:

```idris
knot : Thunk (Stream Int) -> Stream Int
knot self = Cons 0 (Cons 1 (zipWith (\x y -> x + y) self (tail self)))

fibs : () -> Stream Int ! Div
fibs u = force (fix knot)
```

## 10.5 Dynamic meaning (informative; §12.4.5 defines it)

IdyllBoot's evaluator does not implement these natives yet [D-10.2].

- `delay f` makes a thunk holding `f`, unevaluated. `fix f` makes a thunk
  holding `f` and marked as tied.
- The first `force t` runs `f ()` (for a tied thunk, `f t`), keeps the
  value in the thunk, and gives it; every later `force t` gives the kept
  value without running `f` again. A thunk is shared: two readers of one
  thunk cost one working out.
- So a value several readers look at costs one working out, where a
  `codata` value, or a function of `()`, works its answer out at every
  observation.
- A thunk forced during its own first forcing (possible only through `fix`)
  does not end.
- No compact region and no message to another thread may hold a thunk
  (§9.14: a thunk holds a function).

## Sources

- `lib/Std/src/Thunk.idl` (the API and its documentation).
- `compiler/idyllic-typecheck/src/thunks.rs` (`thunk_of`, `thunked`,
  `delayed`, `forced`); `elab.rs:3126-3140` (the subsumption step calling
  `thunked`), `elab.rs:2750-2757` (El-ForceApp), `matching.rs:262-266`
  (El-ForceCase); `linear.rs:96-104, 192` (thunks in linearity);
  `unify.rs:126-133` and `natives.rs:113` (covariance); `compact.rs:136`;
  `termination.rs:1095-1115` (`delay`/`force` in the productivity check).
- `IdyllBoot/src/Elab.idl:2429-2433` (El-ForceApp), `2876-2960`
  (`thunkOf`, `thunked`, delay and force), `3891-3893` (`matchedThunk`).
- `idyll-eval/src/lib.rs` (`Value::Thunk`, `Thunk::{Put, Tied, Kept}`,
  `Frame::Memo`, `Control::Force`, natives at 900-910 and 1036-1038);
  `idyll-eval/tests/thunk.rs`.
- The automatic insertion (PR 329) is on this branch's master: both
  checkers have it and `idyll-eval/tests/thunk.rs`
  (`delay_and_force_are_put_in_where_the_types_say`) exercises it. The
  inlay hint that shows where they are inserted (PR 337) is an editor
  feature and does not change the language.
