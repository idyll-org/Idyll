# 17. AxCut, the lower IR of Glade and Silo

**Status: draft.** This chapter defines *AxCut*: the language Glade (§15) and
Silo (§16) lower every program of Cut to before they compile it, its static
rules, the abstract machine that says what a program of it computes, the
linear form Silo makes of it, and what the lowering from Cut must keep.

**This chapter is normative for Glade and Silo only. It is not part of the
Idyll language.** What an Idyll program means is fixed by chapters 2–13, and
what a runtime must do with the Cut a program is lowered to by chapter 14.
A runtime other than Glade and Silo may compile Cut any way it likes, through
AxCut or not, as long as it meets §14.1.1 and §14.16 (decided by Chris on
2026-12-30: "The silo and glade runtimes aren't defining the semantics of
idyll. Other implementations could still use something else"). Chapters 15
and 16 bind Glade and Silo to this chapter (Requirement 15.4.2, Requirement
16.4.3); this chapter binds nothing else.

## 17.1 Overview

### 17.1.1 Where AxCut sits

```text
Cut text ──read, strip (§14.2, §14.3.9)──▶ Cut ──lower (§17.8)──▶ AxCut ──┬──▶ Glade: bytecode, run by the VM or the JIT (§15.4)
                                                                         └──▶ Silo: linear AxCut (§17.7) ──▶ LLVM ──▶ native code (§16.4)
```

Both runtimes read Cut with the shared back end's reader and lower it with
the shared back end's lowering, `cut::lower::executable` (§17.8.1), so for
one program of Cut they compile **one** program of AxCut. What they do with
it afterwards differs: Glade compiles it to its bytecode as it is; Silo first
makes it linear (§17.7), writing down every share and erase of a reference,
and compiles that to LLVM IR.

**Note.** AxCut is the IR of Schuster, Müller, Ostermann and Brachthäuser,
*Compiling Classical Sequent Calculus to Stock Hardware: The Duality of
Compilation* (OOPSLA 2025), as the back end's crate `axcut` (in Glade's
repository) adapts it. A sequent calculus has producers, consumers and a
*cut* that runs one against the other; AxCut keeps only cuts that meet an
axiom (a variable) on one side, and fuses each with the rule it meets, so
that every statement is a cut and there are no expressions at all. Its
environment is an ordered list of values, a register file, and its one
statement that rearranges the environment, `substitute`, is all of argument
passing: `jump` and `invoke` take no arguments.

### 17.1.2 No text

AxCut is never read: no runtime accepts a text of AxCut, and nothing a front
end writes is AxCut. This chapter defines its **abstract syntax** (§17.3),
which is what the back end's crate represents (`axcut::Program`). What `glade
emit axcut`, `silo emit axcut` and `IDYLL_DUMP_AXCUT` print (§17.10) is for a
person to read and is not a contract.

### 17.1.3 Notation

Names x, y, z, f, k are *positions* in an environment (the crate's `VarId`,
numbers); a program may use a name in more than one block. Labels L name
top-level blocks; tags t are numbers. An **environment** Γ is a finite list
of names, x̄ a list of names, |x̄| its length, `x̄ ++ ȳ` concatenation and
`x :: Γ` the list with x in front. `x ∈ Γ` says x is in the list; `Γ ∖ x` is Γ
without x. The values in force at a point are a list E of the same length as
Γ, and E(x) is the value at x's position. Representations are written ρ
(§17.3.1). Rule names start `AX-`: `AX-WF-` and `AX-Rep-` for the static rules
(§17.4), `AX-` alone for the machine's transitions (§17.6), `AX-L-` for the
linear form (§17.7).

## 17.2 Conformance

**Requirement 17.2.1.** A conforming Glade or Silo must, for every program
P of Cut it accepts, compile exactly the AxCut program `lower(P)` that
§17.8.1 says, and run (or build an executable or library that runs) so that
its observable outcome (§14.1.3) is the one the machine of §17.6 gives
`lower(P)`, with the world's operations as §14.12 says, up to the
differences §14.16.2 allows.

**Requirement 17.2.2.** The lowering must give, for every program it
accepts, a program of AxCut that is well formed (§17.4) and that the machine
never leaves stuck (§17.6.6), and whose outcome is the outcome §14.16
requires of P (Requirement 17.8.2).

**Requirement 17.2.3 (Silo).** What Silo compiles is the linear form of
`lower(P)` (§17.7): it must hold to the ownership rules of §17.7.3, and
erasing its shares, erases, renamings and reuse must give back `lower(P)`'s
meaning (Requirement 17.7.5).

So the outcome of a Glade or Silo run is fixed twice, which must agree: by
§14.16 from the program's meaning, and by this chapter from the AxCut it is
compiled from. Requirement 17.8.2 is what makes them agree.

## 17.3 Abstract syntax

### 17.3.1 Representations

Every name a program binds has a **representation**, which says how its
value is held at run time: what a collector or a reference count has to know
of it (whether it is a pointer), and what native code has to know to read it.

```ebnf
ρ ::= 'ref'          -- a heap object: data, codata, an array, a record, a string, a BigInt, a Ref
    | 'int'          -- a 64-bit Int (and a descriptor, which is a number)
    | 'float'        -- a 64-bit Float
    | 'bits' '(' d ')'   -- any other immediate: (), Bool, Char, a sized integer, a Float32, by its descriptor d
    | 'sym'          -- an interned name (a Cut `sym`): its key, an immediate
    | 'var' '(' n ')'    -- whatever the descriptor held by the name n says, at run time
    | 'unknown'      -- not in a program that lowers (AX-Rep-Known)
```

A **descriptor** is a number that names a representation at run time
(`cut_rt::desc`): 0 `ref`, 1 `int`, 2 `float`, 3 a string, 4 `()`, 5 a `Bool`,
6 a `Char`, 7 a `Float32`, 8–14 the sized integers, 15 *any* (§14.4.3). A
name of representation `var(n)` holds a value only the descriptor held by the
name `n` explains (`n` is `NO_DESC`, 2³² − 1, where nothing binds the
variable; AX-Rep-Desc refuses that in a program).

Cut's representations (§14.4) are lowered so (`cut::lower`, `Lower::rep`):

| Cut | AxCut |
| --- | --- |
| `i64` | `int` |
| `f64` | `float` |
| `f32`, `i8` .. `u64`, `bool`, `char`, `unit` | `bits(d)`, d the type's descriptor |
| `str`, `ptr`, `any` | `ref` |
| `sym` | `sym` |
| `desc` | `int` |
| `'a`, carried by descriptor parameter `d` | `var(n)`, where n is the name `d` is bound to |

**Note.** The crate calls `sym` `Rep::Str`; it is a symbol's key, not a
string, which is `ref` [D-17.1].

### 17.3.2 Programs

A **program** of AxCut is

```text
P ::= ( defs, entry, exports, tables )
def ::= L ↦ (name, module, B)              -- a top-level block, reached by `jump L`
entry ::= L | none
export ::= ( "c-name", L, ρ̄, ρ )            -- a block C calls (§14.15.3)
```

and these **tables**, each a finite map:

| table | maps | normative as |
| --- | --- | --- |
| `tags` | each constructor's symbol to its tag, numbered from 0 per data type in the order declared (§14.3.3) | AX-WF-Let |
| `roles` | each role (§14.5.3) to the constructor that plays it | AX-Branch, primitives that build or read roles |
| `reps` | every name to its representation | §17.4.3, AX-Enter |
| `ctor_fields` | a constructor declared with named fields to their order | AX-Select |
| `results` | a block a runtime starts (each definition's, an export's) to the representation of what it answers | §14.15.3 |
| `threads` | a name holding a thread to the representation of its answer | §14.14 |
| `returns` | the names that are a function's own return continuation | Requirement 17.8.3 (informative to the machine) |
| `continuations` | the other continuations a function makes for itself | Requirement 17.8.3 |
| `frames` | the continuations made for a non-tail call, each entered once | Requirement 17.8.3 |
| `pure` | the definitions whose activation can never be captured | Requirement 17.8.3 |
| `origins` | names that are copies of a variable the source wrote | informative (a debugger's) |

`returns`, `continuations`, `frames` and `pure` say nothing the machine of
§17.6 reads: they are facts the lowering asserts about the program, which
Glade and Silo rely on to keep continuations on a stack instead of the heap
(§15.4.1, §16.4). Requirement 17.8.3 says what each asserts.

### 17.3.3 Blocks

```ebnf
B ::= '(' x̄ ')' '⇒' s
```

A **block**'s parameters name **the whole environment** it runs in, in
order, not only what is new to it: a block is entered with a list of values
exactly as long as its parameters (AX-Enter), and its body sees those values
by those names and no others.

### 17.3.4 Statements

```ebnf
s ::= 'substitute' '[' x̄ ']' 'in' B           -- rebuild the environment as x̄, and run B
    | 'jump' L                                  -- run block L, the environment as it is
    | 'let' x '=' K '#' t '(' ȳ ')' ';' s        -- build data, bind it to x in front
    | 'switch' x '{' ( t '⇒' B )* 'else' '⇒' B '}' -- take data apart by its tag
    | 'new' f '[' x̄ ']' '{' B₀ .. B_{m−1} '}' ';' s -- build codata: an object of m methods
    | 'invoke' f '#' m                          -- enter method m of object f, consuming f
    | 'extern' o '(' x̄ ')' '{' B̄ '}'             -- an operation; its blocks are its continuations
    | 'error' STRING                            -- stop, saying why
    | 'mark' ℓ s                                -- s, written at source position ℓ; does nothing
```

There are no expressions. A literal is an `extern` that produces it; `if` is
an `extern` with two continuations; a call is a `substitute` that puts the
arguments where the callee's parameters are, then a `jump` or an `invoke`.

- `let` builds a constructor's value from the fields named, and binds it in
  front of the environment. It reads its fields and leaves them in the
  environment.
- `switch` keeps its scrutinee: an arm's block is entered with the
  constructor's fields in front of the environment as it stands, scrutinee
  included.
- `new` builds an object: the values of its captures, and its methods. A
  method's block is entered with the captures' values followed by what the
  caller arranged. A closure, a continuation, a resumption and a handler's
  clause are all objects; a function's return is `invoke k#0`.
- `invoke` is the one statement that **consumes** what it names: the method
  runs in the object's captures followed by the environment *without* the
  object.
- `mark` is not in the paper. It carries a position for a debugger
  (`cut::lower::debuggable`, §15.8), and `cut::strip` leaves none in a program
  built to run (§14.3.9).

### 17.3.5 Operations

```ebnf
o ::= 'lit' l                      -- produce the literal l
    | 'prim' p                     -- a primitive (§14.9), on its arguments
    | 'primk' p l                  -- a binary primitive whose right operand is the literal l
    | 'branch'                     -- choose a continuation by a Bool
    | 'branchprim' p               -- choose by a comparison of two values
    | 'branchprimk' p l            -- choose by a comparison with a literal
    | 'record' '[' ℓ̄ ']'           -- build a record, one value per label
    | 'select' ℓ π?                -- r.ℓ; π the label's place where the record's type says
    | 'extend' ℓ π?                -- { r | ℓ = v }
    | 'array'                      -- the builtin Array of the arguments, in order
    | 'native' E '.' op            -- an operation no handler answers: the world's (§14.12)
    | 'field' i                    -- field i of data, a tuple or an array
```

Literals `l` are an `Int`, a `BigInt` (from an `i64`), a `Float`, a sized
integer already wrapped to its width, a `Float32`, a string, a symbol, a
`Char`, a `Bool` or `()` (`cut_rt::Lit`).

| o | arguments | continuations | each continuation's block takes |
| --- | --- | --- | --- |
| `lit l` | 0 | 1 | the literal, then the environment |
| `prim p` | p's arity (`cut_rt::Prim::arity`) | 1 | the result, then the environment |
| `primk p l` | p's arity − 1 | 1 | the result, then the environment |
| `branch` | 1 | 2: false first | the environment |
| `branchprim p` | p's arity | 2: false first | the environment |
| `branchprimk p l` | p's arity − 1 | 2: false first | the environment |
| `record [ℓ₁..ℓₙ]` | n | 1 | the record, then the environment |
| `select ℓ π?` | 1 | 1 | the value, then the environment |
| `extend ℓ π?` | 2 | 1 | the record, then the environment |
| `array` | any | 1 | the array, then the environment |
| `native E.op` | 1: the operation's argument; `()` for none, a `#tuple` of them for several | 1 | the answer, then the environment |
| `field i` | 1 | 1 | the field, then the environment |

Idyll's lowering writes no `record`, `select` or `extend` (§14.3.6).

## 17.4 Well-formed AxCut

These are the static rules a program of AxCut must keep. They are checked of
everything the lowering makes (§17.11); a runtime may assume them and need
not check them.

### 17.4.1 Judgments

- `⊢ P ok`, read "program P is well formed";
- `⊢_P B ok`, read "block B is well formed in P";
- `Γ ⊢_P s ok`, read "statement s, run in environment Γ, is well formed".

P is left implicit below. `params(L)` is the parameter list of the block
labelled L. A **transfer** is a `jump` or an `invoke`, under any `mark`s.

### 17.4.2 Rules

$$
\dfrac{\text{labels distinct} \qquad
       (\mathit{entry} = L \Rightarrow |\mathit{params}(L)| = 1) \qquad
       \mathit{entry} = \mathsf{none} \Rightarrow \mathit{exports} \neq \varnothing \qquad
       \vdash B_L\ \mathsf{ok}\ \text{for every def}}
      {\vdash P\ \mathsf{ok}}
\;\textsf{(AX-WF-Prog)}
$$

The entry's block takes one parameter, the continuation the program's answer
goes to (AX-Start). An export's label must be a definition's; its block takes
the export's parameters and then the continuation it answers through.

$$
\dfrac{\bar x \text{ pairwise distinct} \qquad \bar x \vdash s\ \mathsf{ok}}
      {\vdash (\bar x) \Rightarrow s\ \mathsf{ok}}
\;\textsf{(AX-WF-Block)}
$$

$$
\dfrac{\bar y \subseteq \Gamma \qquad |\bar y| = |\bar z| \qquad \vdash (\bar z) \Rightarrow s\ \mathsf{ok}}
      {\Gamma \vdash \mathsf{substitute}\,[\bar y]\ \mathsf{in}\ (\bar z) \Rightarrow s\ \mathsf{ok}}
\;\textsf{(AX-WF-Subst)}
\qquad
\dfrac{L \in \mathrm{dom}(\mathit{defs}) \qquad |\Gamma| = |\mathit{params}(L)|}
      {\Gamma \vdash \mathsf{jump}\ L\ \mathsf{ok}}
\;\textsf{(AX-WF-Jump)}
$$

A selection may name a name more than once (each is a copy of one value), and
need not name every name of Γ: what it leaves out is gone from the block it
enters.

$$
\dfrac{\bar y \subseteq \Gamma \qquad x \notin \Gamma \qquad \mathit{tags}(K) = t \qquad x :: \Gamma \vdash s\ \mathsf{ok}}
      {\Gamma \vdash \mathsf{let}\ x = K\#t(\bar y);\ s\ \mathsf{ok}}
\;\textsf{(AX-WF-Let)}
$$

$$
\dfrac{x \in \Gamma \qquad t_i \text{ distinct} \qquad
       |\bar z_i| \ge |\Gamma| \quad \vdash (\bar z_i) \Rightarrow s_i\ \mathsf{ok}\ \text{(each arm)} \qquad
       |\bar w| = |\Gamma| \quad \vdash (\bar w) \Rightarrow s\ \mathsf{ok}}
      {\Gamma \vdash \mathsf{switch}\ x\ \{\, t_i \Rightarrow (\bar z_i) \Rightarrow s_i \,;\ \mathsf{else} \Rightarrow (\bar w) \Rightarrow s \,\}\ \mathsf{ok}}
\;\textsf{(AX-WF-Switch)}
$$

The first |z̄ᵢ| − |Γ| parameters of an arm name the fields of the constructor
of tag tᵢ, and the rest the environment, position by position: an arm may
give the environment's values other names. How many fields a tag's
constructor has is not in the program, so AX-Enter, not this rule, holds an
arm to it [D-17.5].

$$
\dfrac{\bar y \subseteq \Gamma \qquad f \notin \Gamma \qquad
       |\bar z_j| \ge |\bar y| \quad \vdash (\bar z_j) \Rightarrow s_j\ \mathsf{ok}\ \text{(each method)} \qquad
       f :: \Gamma \vdash s\ \mathsf{ok}}
      {\Gamma \vdash \mathsf{new}\ f\,[\bar y]\ \{\, (\bar z_0) \Rightarrow s_0 \ldots (\bar z_{m-1}) \Rightarrow s_{m-1} \,\};\ s\ \mathsf{ok}}
\;\textsf{(AX-WF-New)}
$$

A method's first |ȳ| parameters name the captures, and the rest what an
`invoke` of it is given.

$$
\dfrac{f \in \Gamma}{\Gamma \vdash \mathsf{invoke}\ f\#m\ \mathsf{ok}}
\;\textsf{(AX-WF-Invoke)}
\qquad
\dfrac{}{\Gamma \vdash \mathsf{error}\ \texttt{"m"}\ \mathsf{ok}}
\;\textsf{(AX-WF-Error)}
\qquad
\dfrac{\Gamma \vdash s\ \mathsf{ok}}{\Gamma \vdash \mathsf{mark}\ \ell\ s\ \mathsf{ok}}
\;\textsf{(AX-WF-Mark)}
$$

$$
\dfrac{\bar y \subseteq \Gamma \qquad |\bar y| = \mathit{args}(o) \qquad
       (\bar B, e) = \begin{cases} (B_{\mathit{false}}\,B_{\mathit{true}},\ 0) & o \text{ a branch} \\ (B,\ 1) & \text{otherwise} \end{cases} \qquad
       |\mathit{params}(B_i)| = e + |\Gamma| \quad \vdash B_i\ \mathsf{ok}}
      {\Gamma \vdash \mathsf{extern}\ o(\bar y)\ \{\bar B\}\ \mathsf{ok}}
\;\textsf{(AX-WF-Extern)}
$$

where args(o) is the table of §17.3.5 (any number for `array`).

Every environment a well-formed program is in force with therefore has its
names distinct: blocks' parameters are (AX-WF-Block), and `let` and `new` bind
names the environment has not (AX-WF-Let, AX-WF-New). So E(x) is the value at
the one position of x.

### 17.4.3 Representations

$$
\dfrac{x \text{ is bound by } P \qquad \mathit{reps}(x) = \rho \qquad \rho \neq \mathsf{unknown}}
      {\vdash_P x\ \mathsf{represented}}
\;\textsf{(AX-Rep-Known)}
$$

Every name a block's parameters, a `let` or a `new` binds has a
representation in `reps`, and none is `unknown`.

$$
\dfrac{\Gamma \text{ in force at } s \qquad s \text{ not a transfer} \qquad x \in \Gamma \qquad \mathit{reps}(x) = \mathsf{var}(n)}
      {n \neq \mathsf{NO\_DESC} \qquad n \in \Gamma}
\;\textsf{(AX-Rep-Desc)}
$$

**Descriptors travel with what they describe**: wherever a name of a
variable's representation is in an environment that is not at that moment
being handed over by a `jump` or an `invoke`, the name holding its
descriptor is in the same environment. (The back end's `axcut::describe`
adds each descriptor to the environments that lack it, as closure
conversion adds a captured variable.) A collector that meets the name, or a
share or an erase of it (§17.7), reads the descriptor to know whether it is
a pointer.

$$
\dfrac{n \in \mathit{frames} \cup \mathit{returns} \cup \mathit{continuations}}
      {n \text{ is bound by } P}
\;\textsf{(AX-Tab)}
$$

## 17.5 Values and configurations

### 17.5.1 Values

```text
v ::= n | big(n) | r | w_k(b) | r₃₂ | true | false | 'c' | () | "s"       -- immediates and strings
    | K#t(v̄)                         -- data: a constructor, its tag and its fields (a tuple is K = #tuple)
    | #[v̄]                           -- the builtin Array
    | {ℓ = v, ..}                     -- a record
    | ref ι | marr ι                  -- a mutable cell, a mutable array: locations in the store σ
    | obj(v̄, B̄)                       -- codata: captured values, and its methods
    | halt                            -- the continuation the entry is given
    | compact(v, ι)                   -- a value in a compact region ι (§14.9.10)
```

A value **fits** a representation, `v ⊨_E ρ`, when:

| ρ | v ⊨_E ρ when v is |
| --- | --- |
| `ref` | data, an array, a record, a cell, a mutable array, an object, `halt`, a compact value, a `BigInt` or a string |
| `int` | an `Int` |
| `float` | a `Float` |
| `bits(d)` | the immediate descriptor d says: `()`, a `Bool`, a `Char`, a `Float32`, a word of d's width; anything for d = *any* |
| `sym` | a symbol |
| `var(n)` | what the descriptor E(n) says, as for `bits`; anything when n is not in Γ and the block's body is a transfer |
| `unknown` | nothing |

### 17.5.2 Configurations

A **configuration** of one thread is `⟨s, Γ, E, σ, G⟩`: the statement to
run, the environment's names and its values (|Γ| = |E|), the store σ of
cells, mutable arrays and compact regions, and the thread's **globals** G, a
finite map from numbers to values (§17.8.4). A configuration is **final**
when it is `ret v` (the entry's continuation was given v), `stop m` or `exit
n`.

**Entering** a block (the one place an environment is replaced):

$$
\dfrac{|\bar y| = |\bar v| \qquad v_i \models_{\bar v} \mathit{reps}(y_i)\ \text{for each } i}
      {\mathit{enter}((\bar y) \Rightarrow s,\ \bar v,\ \sigma, G) = \langle s,\ \bar y,\ \bar v,\ \sigma, G \rangle}
\;\textsf{(AX-Enter)}
$$

where the fit of a `var(n)` name is read against the descriptor among v̄, and
holds unread when n is not among ȳ and s is a transfer (a descriptor need
not travel with a value only being handed over, AX-Rep-Desc). Binding a name
in front (AX-Let, AX-New) holds its value to its representation the same
way.

## 17.6 The machine

A program runs by the transitions below, one at a time, on the
configuration of each thread. The machine is the reference semantics of
AxCut: the back end's `axcut::machine` is a transcription of it (and of the
paper's `Semantics.idr`), and Glade's bytecode and Silo's native code are
compiled from AxCut so as to take, in effect, the same transitions.

### 17.6.1 Rearranging and transferring

$$
\dfrac{}{\langle \mathsf{substitute}\,[\bar y]\ \mathsf{in}\ B,\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B,\ E(\bar y),\ \sigma, G)}
\;\textsf{(AX-Subst)}
$$

$$
\dfrac{\mathit{defs}(L) = B}{\langle \mathsf{jump}\ L,\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B,\ E,\ \sigma, G)}
\;\textsf{(AX-Jump)}
$$

`jump` changes nothing but which block runs: the values stay in their
positions and take the target's parameters as their names. That is why a
call is a `substitute` and then a `jump`, and why a top-level definition is
reached by a `jump` and recursion needs no back-patching.

### 17.6.2 Data

$$
\dfrac{}{\langle \mathsf{let}\ x = K\#t(\bar y);\ s,\ \Gamma, E, \sigma, G\rangle \longrightarrow \langle s,\ x :: \Gamma,\ K\#t(E(\bar y)) :: E,\ \sigma, G\rangle}
\;\textsf{(AX-Let)}
$$

$$
\dfrac{E(x) = K\#t(\bar v) \qquad (t \Rightarrow B) \in \mathit{arms}}
      {\langle \mathsf{switch}\ x\ \{\mathit{arms};\ \mathsf{else} \Rightarrow B'\},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B,\ \bar v \mathbin{++} E,\ \sigma, G)}
\;\textsf{(AX-Switch)}
$$

$$
\dfrac{E(x) = K\#t(\bar v) \qquad t \notin \mathit{tags}(\mathit{arms})}
      {\langle \mathsf{switch}\ x\ \{\mathit{arms};\ \mathsf{else} \Rightarrow B'\},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B',\ E,\ \sigma, G)}
\;\textsf{(AX-Switch-Else)}
$$

An arm's block is entered with the fields in front of the environment as it
stands, the scrutinee included; the default with the environment alone. A
`switch` of a value that is not data is stuck [D-17.4].

### 17.6.3 Codata

$$
\dfrac{}{\langle \mathsf{new}\ f\,[\bar y]\ \{\bar B\};\ s,\ \Gamma, E, \sigma, G\rangle \longrightarrow \langle s,\ f :: \Gamma,\ \mathsf{obj}(E(\bar y), \bar B) :: E,\ \sigma, G\rangle}
\;\textsf{(AX-New)}
$$

$$
\dfrac{E(f) = \mathsf{obj}(\bar v, B_0 \ldots B_{k-1}) \qquad m < k}
      {\langle \mathsf{invoke}\ f\#m,\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B_m,\ \bar v \mathbin{++} (E \setminus f),\ \sigma, G)}
\;\textsf{(AX-Invoke)}
$$

where E ∖ f is E without the value at f's position. The method runs in its
captures, then what the caller left in the environment beside the object:
the `substitute` before every `invoke` puts the arguments there.

$$
\dfrac{E(f) = \mathsf{halt} \qquad E \setminus f = [v]}
      {\langle \mathsf{invoke}\ f\#m,\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathsf{ret}\ v}
\;\textsf{(AX-Halt)}
$$

Invoking the entry's continuation is how a program **returns**: the
`substitute` before it left exactly the answer beside it.

### 17.6.4 Operations

$$
\dfrac{(v, \sigma', G') = \delta(o, E(\bar y), \sigma, G) \qquad o \text{ not a branch}}
      {\langle \mathsf{extern}\ o(\bar y)\ \{B\},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B,\ v :: E,\ \sigma', G')}
\;\textsf{(AX-Extern)}
\qquad
\dfrac{\delta(o, E(\bar y), \sigma, G) = \mathsf{stop}\ m}
      {\langle \mathsf{extern}\ o(\bar y)\ \{\bar B\},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathsf{stop}\ m}
\;\textsf{(AX-Extern-Stop)}
$$

δ is what each operation gives:

- `lit l`: the literal's value (an `i64` widened for a `BigInt`).
- `prim p` and `primk p l`: what §14.9 says p gives its arguments (with l
  after them, for `primk`), in the store; the back end's own primitives are
  in §17.6.5. Where §14.9 says p stops, the extern stops; where it exits the
  program, `exit n`.
- `record`, `select`, `extend`: the record of the labels and values; the value
  of the label (of a record, or, for a constructor declared with named
  fields, the field `ctor_fields` puts there); a copy with the label set.
  Selecting a label that is not there stops.
- `array`: `#[v̄]`.
- `field i`: field i of data or of an array; a field that is not there is
  stuck.
- `native E.op`: the world's answer to the operation the program's `native`
  table bound E.op to (§14.12), performed in the world. An operation bound
  to nothing stops ("unhandled effect") [D-17.3].

$$
\dfrac{b = \mathit{test}(o, E(\bar y)) \qquad B = \begin{cases} B_{\mathit{true}} & b \\ B_{\mathit{false}} & \neg b \end{cases}}
      {\langle \mathsf{extern}\ o(\bar y)\ \{B_{\mathit{false}}\ B_{\mathit{true}}\},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathit{enter}(B,\ E,\ \sigma, G)}
\;\textsf{(AX-Branch)}
$$

where test(`branch`, [v]) is v, a `Bool` (or a constructor of the roles
`true` and `false`, §14.5.3); test(`branchprim p`, v̄) is δ(`prim p`, v̄); and
test(`branchprimk p l`, v̄) is δ(`prim p`, v̄ ++ [l]). The false continuation
is first, as Cut's tests are (§14.9). A branch on anything else is stuck
[D-17.4]. A branch leaves the environment as it was.

### 17.6.5 The back end's own primitives

These are made by the lowering (§14.9.12) and written by no front end.

| primitive | δ |
| --- | --- |
| `globalReady(i)` | `true` when G(i) is defined, else `false` |
| `globalGet(i)` | G(i); stuck when undefined |
| `globalSet(i, v)` | `()`, and G becomes G[i ↦ v] |
| `once()` | a fresh cell holding `false` |
| `takeOnce(c)` | `true`, and c set to `true`, when c held `false`; `false` otherwise |
| `setField(d, i, v)` | `()`, and field i of the data value d is v, in place: written only to a cell that tail recursion modulo context built and nothing else can see (§17.8.2) |
| `enter()`, `reattach(..)` | `()` |
| `detach()` | a fresh cell |

On the machine every continuation is an object on the heap, so `enter`,
`detach` and `reattach` (which give a handled body a stack segment of its
own, cut the segments between a `perform` and its handler off, and put them
back, §17.8.3) have nothing to do but answer; on Glade and Silo they do it,
and Requirement 17.8.2 says that may not change the outcome. A one-shot
resumption resumed again stops ("continuation resumed more than once"):
the lowering checks it with `takeOnce` (§17.8.3).

### 17.6.6 Errors, marks, and being stuck

$$
\dfrac{}{\langle \mathsf{error}\ \texttt{"m"},\ \Gamma, E, \sigma, G\rangle \longrightarrow \mathsf{stop}\ m}
\;\textsf{(AX-Error)}
\qquad
\dfrac{}{\langle \mathsf{mark}\ \ell\ s,\ \Gamma, E, \sigma, G\rangle \longrightarrow \langle s,\ \Gamma, E, \sigma, G\rangle}
\;\textsf{(AX-Mark)}
$$

A configuration that is not final and that no rule applies to is **stuck**:
entering a block with the wrong number of values or a value that does not
fit (AX-Enter), invoking something that is not an object or a method it
does not have, halting with other than one value beside `halt`, a `switch`
or a branch of a value of the wrong kind, a primitive given values of the
wrong shape. A stuck configuration is the lowering's mistake, never the
program's: Requirement 17.2.2 says the lowering makes no program that gets
stuck, and a runtime may do anything with one. **Note.** The machine says
what went wrong and stops, which is what makes it a test of the lowering:
"the register allocation is implicit in the IR" is a claim AX-Enter checks
at every block.

### 17.6.7 Starting and ending

$$
\dfrac{\mathit{entry} = L \qquad \mathit{defs}(L) = (k) \Rightarrow s}
      {P \text{ starts as } \langle s,\ [k],\ [\mathsf{halt}],\ \varnothing,\ \varnothing \rangle}
\;\textsf{(AX-Start)}
$$

A run is a sequence of transitions from the start. Its outcome is §14.11's:
it **returned** v at `ret v` (for a program built to run, the lowering has
already written an answer of `answer str` to standard output, §17.8.1, so v
is `()`), **exited** with n at `exit n`, was **stopped** at `stop m`, and
**did not end** if the sequence is infinite. What it wrote is what its
`native` operations wrote, in order.

**Threads.** Each thread is a configuration of its own, with its own store
and globals (what crosses between threads is copied, §14.14.1). A thread is
started by the primitive `threadSpawn(d, f)`, whose new thread runs `invoke
f#0` in an environment of f and `halt`; d is the descriptor of what it
answers (`threads`). How threads interleave is §14.14's.

## 17.7 Linear AxCut (Silo)

Silo manages memory by reference counting, as the paper does, and so needs
what the paper's AxCut has and the shared AxCut leaves out: an environment
in which every reference is used exactly once. Silo's linearization
(`silo_llvm::linear`) makes that form of the program before it emits LLVM.
Glade, which collects, compiles AxCut as it is and has no linear form.

### 17.7.1 Syntax

```text
l ::= share x; l                          -- one reference more to x
    | erase x; l                          -- one reference fewer: x given up
    | rename [y₁ ← x₁, ..]; l              -- each yᵢ is now what xᵢ was, and xᵢ is gone (emits nothing)
    | let x = K#t(ȳ) [in τ]; l             -- build data, consuming ȳ; in the block τ holds, if given
    | switch x { arm* ; else[keep] ⇒ l }
    | clean τ; l                           -- give the reuse token τ back unused
    | dropreuse x [z̄] as τ; l              -- erase x, whose fields a kept arm loaded as z̄, binding τ
    | new f [x̄] { LB* } [frame]; l         -- build codata, consuming x̄ (but for what a frame borrows)
    | invoke f#m(ȳ)                        -- consuming f and ȳ
    | jump L(ȳ)                            -- consuming ȳ, but for what L's block borrows
    | extern o(x̄) { (z̄) ⇒ l, .. }           -- borrowing x̄, but for the one argument o consumes
    | error "m"
arm ::= t (z̄) [τ] [keep] ⇒ l                -- consumes the scrutinee, unless keep
LB  ::= (x̄ with β̄) ⇒ l                     -- a block, βᵢ saying whether xᵢ is borrowed
```

`jump` and `invoke` name their arguments again here (what the `substitute`
before them selected, after renaming), and an `extern`'s continuations bind
only its results: the rest of the environment carries on under its names, or
those a `rename` gives it.

### 17.7.2 What is counted

A name is **counted** when its representation is `ref` or `var(n)`, or none
is written: only references are counted (a `var(n)` value as its descriptor
says, at run time). Sharing and erasing a name that is not counted would do
nothing, so none is written; the rules below track counted names only, and
every other name is in scope as in AxCut.

### 17.7.3 Ownership

**Judgment.** `Ω; Β ⊢ l lin`, read "l, run owning Ω and borrowing Β, uses
every reference it owns exactly once". Ω is a multiset of counted names, one
element for each reference to that name's value the code owns; Β is the set
of names it may read without owning (borrowed). A name is **available** when
it is in Ω or Β. A block `(x̄ with β̄) ⇒ l` is checked with Ω the xᵢ that are
counted and not borrowed, and Β those borrowed (AX-L-Block).

$$
\dfrac{x \text{ available} \qquad \Omega + x;\ \mathrm{B} \vdash l\ \mathsf{lin}}{\Omega; \mathrm{B} \vdash \mathsf{share}\ x;\ l\ \mathsf{lin}}\;\textsf{(AX-L-Share)}
\qquad
\dfrac{\Omega; \mathrm{B} \vdash l\ \mathsf{lin}}{\Omega + x;\ \mathrm{B} \vdash \mathsf{erase}\ x;\ l\ \mathsf{lin}}\;\textsf{(AX-L-Erase)}
$$

Sharing a borrowed name gives the code a reference of its own to it; that is
how a borrowed value is consumed.

$$
\dfrac{\Omega = \Omega_0 + \{x_i \mid x_i \in \Omega\} \qquad
       \Omega_0 + \{y_i \mid x_i \in \Omega\};\ \mathrm{B} \cup \{y_i \mid x_i \in \mathrm{B}\} \vdash l\ \mathsf{lin}}
      {\Omega; \mathrm{B} \vdash \mathsf{rename}\,[y_1 \leftarrow x_1, \ldots];\ l\ \mathsf{lin}}
\;\textsf{(AX-L-Rename)}
$$

All pairs at once: a name renamed twice (after a share) takes one reference
to each new name.

$$
\dfrac{\Omega = \Omega_0 + \bar y_{\mathit{counted}} \;[+\ \tau] \qquad \Omega_0 + x;\ \mathrm{B} \vdash l\ \mathsf{lin}}
      {\Omega; \mathrm{B} \vdash \mathsf{let}\ x = K\#t(\bar y)\ [\mathsf{in}\ \tau];\ l\ \mathsf{lin}}
\;\textsf{(AX-L-Let)}
$$

A `let` consumes its fields (they are stored in the new block) and, when it
builds in a reuse token's block, the token.

$$
\dfrac{\begin{array}{c}
       x \in \Omega \qquad
       \text{each arm } t\,(\bar z)\,[\tau] \Rightarrow l_t \text{ not } \mathsf{keep}:\ (\Omega - x) + \bar z_{\mathit{counted}}\,[+\,\tau];\ \mathrm{B} \vdash l_t\ \mathsf{lin} \\
       \text{each arm } t\,(\bar z)\ \mathsf{keep} \Rightarrow l_t:\ \Omega;\ \mathrm{B} \cup \bar z \vdash l_t\ \mathsf{lin} \qquad
       \Omega - x\ (\text{or } \Omega \text{ if } \mathsf{keep});\ \mathrm{B} \vdash l_{\mathit{else}}\ \mathsf{lin}
       \end{array}}
      {\Omega; \mathrm{B} \vdash \mathsf{switch}\ x\ \{\ldots\}\ \mathsf{lin}}
\;\textsf{(AX-L-Switch)}
$$

An arm that consumes the scrutinee owns its fields (it loads them: the
paper's *release*) and, when something on its way can build in the
scrutinee's block, a reuse token τ for it. An arm that still wants the
scrutinee whole keeps it and borrows its fields (sharing what it consumes of
them). A switch on a borrowed name keeps it in every arm.

$$
\dfrac{\Omega; \mathrm{B} \vdash l\ \mathsf{lin}}{\Omega + \tau;\ \mathrm{B} \vdash \mathsf{clean}\ \tau;\ l\ \mathsf{lin}}\;\textsf{(AX-L-Clean)}
\qquad
\dfrac{\Omega + \tau;\ \mathrm{B} \vdash l\ \mathsf{lin}}{\Omega + x;\ \mathrm{B} \vdash \mathsf{dropreuse}\ x\,[\bar z]\ \mathsf{as}\ \tau;\ l\ \mathsf{lin}}\;\textsf{(AX-L-DropReuse)}
$$

$$
\dfrac{\begin{array}{c}
       \Omega = \Omega_0 + \{x_i \text{ counted} \mid \neg\beta_i\} \qquad x_i \text{ available where } \beta_i \qquad
       \Omega_0 - \bar\tau + f;\ \mathrm{B}' \vdash l\ \mathsf{lin} \\
       \text{each method } (\bar z \text{ with } \bar\beta') \Rightarrow l_j \text{ checked by AX-L-Block, owning also the tokens } \bar\tau \text{ it uses, for a frame}
       \end{array}}
      {\Omega; \mathrm{B} \vdash \mathsf{new}\ f\,[\bar x]\ \{\ldots\}\ [\mathsf{frame}];\ l\ \mathsf{lin}}
\;\textsf{(AX-L-New)}
$$

A `new` consumes its captures, stored in the object, but for the ones a
frame's method borrows (β, the method's flags for its first |x̄|
parameters): a frame made in a block whose activation cannot be captured
(`pure`), and handed straight on as the one continuation of a jump, runs
before the block's caller goes on, so it may borrow what the block borrowed.
A frame may take a reuse token into its method, which then owns it
(AX-L-Token): the code after a non-tail call can build in the block taken
apart before it. After a frame is made, what it took that the jump still
reads is borrowed (Β′ = Β ∪ those), the frame keeping it alive.

$$
\dfrac{\Omega = f + \bar y_{\mathit{counted}}}{\Omega; \mathrm{B} \vdash \mathsf{invoke}\ f\#m(\bar y)\ \mathsf{lin}}\;\textsf{(AX-L-Invoke)}
\qquad
\dfrac{\Omega = \{y_i \text{ counted} \mid \neg\beta_i^L\} \qquad y_i \text{ available where } \beta_i^L}
      {\Omega; \mathrm{B} \vdash \mathsf{jump}\ L(\bar y)\ \mathsf{lin}}\;\textsf{(AX-L-Jump)}
$$

At a transfer, Ω must be exactly what is handed over (**AX-L-End**): nothing
owned is left behind, never to be erased, and nothing is handed over that
is not owned. β^L are the flags of L's block: an argument to a borrowing
parameter is lent, not given. (Silo makes, for a caller that would hand an
owned value to a borrowing parameter, a copy of the block in which that
parameter is owned, and jumps to the copy: so this rule holds as written.)

$$
\dfrac{\bar x \text{ available} \qquad \Omega' = \Omega - x_c \text{ if } o \text{ consumes its argument } c \text{, else } \Omega \qquad
       \Omega' + \bar z_{j,\mathit{counted}};\ \mathrm{B} \vdash l_j\ \mathsf{lin}\ \text{(each continuation)}}
      {\Omega; \mathrm{B} \vdash \mathsf{extern}\ o(\bar x)\ \{(\bar z_j) \Rightarrow l_j\}\ \mathsf{lin}}
\;\textsf{(AX-L-Extern)}
$$

A primitive borrows its arguments, but for `arrayPush` and `arrayConcat`
and an `extend` whose place is known, which consume their first (they grow
it in place when nobody else holds it: `silo_llvm::emit::consumes`). A
primitive that runs the code after it later, as a closure (`enter`,
`detach`, `reattach`), may carry into it only what a closure captures: what
that code reads that is borrowed is shared first.

$$
\dfrac{}{\Omega; \mathrm{B} \vdash \mathsf{error}\ \texttt{"m"}\ \mathsf{lin}}
\;\textsf{(AX-L-Error)}
$$

A program that stops gives nothing back, and need not.

**Which blocks.** The rules hold of every block that can run: the entry, the
exports, and every block a block that can run jumps to (**AX-L-Reach**).
Silo compiles the others too, linearized as if called with everything
owned, and never enters them.

### 17.7.4 Borrowed parameters

Which parameters of each definition are borrowed is worked out over the
whole program (`linear::program`): each starts borrowed, and becomes owned
when its block consumes it or when a switch on it could rebuild in its
block, until nothing changes (after Lean 4's borrow inference). A block that
something outside the program enters (the entry, an export) owns everything
it is given.

### 17.7.5 What linearity keeps

**Requirement 17.7.5.** For every program `lower(P)`, the linear form Silo
compiles

1. holds to the rules of §17.7.3 (AX-L-*) in every block that can run;
2. *erases* to `lower(P)`: removing every `share`, `erase`, `clean`,
   `dropreuse` and reuse token, putting each `rename` back as the
   `substitute` it came from, and each `jump L′` to a copy back as `jump L`,
   gives a program with the transitions of `lower(P)`;
3. computes the same outcome as `lower(P)` on the machine of §17.6. In
   particular, reusing a block in place (a `let` in a token, an `arrayPush`
   into a uniquely held array) must never be observable (Requirement 16.4.1,
   §14.9.9), and a reference's count is never observable.

**Note.** How the counts behave (a block's count is the references to it
besides one; erasing the last frees it a step at a time; a `switch` or an
`invoke` that loads from a uniquely held block moves its fields out) is
Silo's design (`docs/SILO.md`, "Linearity", "Acquiring and releasing,
lazily") and imposes nothing more.

## 17.8 Lowering Cut to AxCut

### 17.8.1 The lowering

The lowering both runtimes use is the shared back end's
`cut::lower::executable` (Glade's `crates/glade-cli/src/cut.rs`, `lowered`;
Silo's `crates/silo-cli/src/cut.rs`). On a program P of Cut, read and with
its positions and names stripped (§14.3.9), it

1. checks that every word given to an `any` is one (§14.6.4);
2. makes P better (`cut::lower::optimized`): copies each generic definition
   for the representations it is called at (`specialize`), inlines small
   definitions (`inline`), and makes calls under a constructor tail calls
   that fill the constructor in (`trmc`, tail recursion modulo context,
   which `setField` writes, §17.6.5);
3. makes each top-level value a definition that computes it when it is
   first read and keeps it (§17.8.4);
4. lowers every definition, as §17.8.2 sketches, with effects by evidence
   (§17.8.3), and makes a block `#start` that builds the empty evidence,
   computes each top-level value that might perform an effect, in order, and
   calls the entry;
5. gives every environment the descriptors its values need
   (`axcut::describe::close`, AX-Rep-Desc);
6. writes a program whose `answer` is `str` so that the entry writes its
   answer to standard output and returns `()`.

It refuses a program with a `μ` where a value is wanted, anywhere but as the
argument of a definition whose parameter says how it is represented
(C-Read-Mu, §14.6.1). The tuning variables of §15.10 (`IDYLL_CUT_*`) turn
these passes off or change them, to measure them by: **Requirement 17.8.1.**
no setting of them may change the outcome.

**Requirement 17.8.2 (the lowering keeps the meaning).** For every
well-formed program P of Cut that the lowering accepts, the machine's run of
`lower(P)` (§17.6), with the world as §14.12 says, has the same observable
outcome as the one §14.16 requires of P, up to the differences §14.16.2
allows. So, for a program P lowered from an Idyll program Q (§14.8), it is
the outcome of Q by chapter 12.

**Requirement 17.8.3 (the tables are true).**

- Each name in `frames` is bound by a `new` whose object is invoked at most
  once, by the call it was made for returning through it, after everything
  made after it is dead: a runtime may keep it on a stack (Glade's frame
  stack, Silo's native stack).
- A block in `pure` performs nothing, handles nothing and calls nothing that
  might: no continuation made in it can be captured.
- `returns` holds each name that is a function's own return continuation,
  and `continuations` the other continuations a function makes for itself,
  each bound once.
- `results(L)` is the representation of what block L gives its
  continuation, and `threads(x)` of what the thread x holds answers.

A wrong entry is the lowering's mistake, not the program's; the machine does
not read the tables, so only Glade and Silo can go wrong by one.

### 17.8.2 How each Cut form lowers (informative)

Lowering decides what is in the environment at each point, and writes each
cut as the statement it is (`crates/cut/src/lower.rs`, module documentation):

| Cut | AxCut |
| --- | --- |
| `<K(x, ..) \| μ̃ y. s>` | `let y = K#t(x, ..); s` |
| `<cocase {..} \| μ̃ f. s>` | `new f [what its methods mention] {..}; s` |
| `<x \| case { K(..) => s }>` | `switch x { #t (fields, env) => s }` |
| `<f \| m(x, ..; k, ..)>` | `substitute [f, x, .., k, ..]; invoke f#m` |
| `<x \| k>` | `substitute [k, x]; invoke k#0` |
| `f(x, ..; k, ..)` | `substitute [x, .., k, .., ev]; jump f` |
| `prim op(x, ..; c)` | `extern op(x, ..) -> (r, env); r given to c` |
| a consumer that is not a name (`μ̃`, `case`) where one is passed | an object of one method that takes the value, capturing what it mentions |

Every definition and method takes one parameter more than Cut writes, last:
the evidence (§17.8.3).

### 17.8.3 Effects: evidence

AxCut has no handlers. Effects are lowered by **evidence passing**: the
handlers in scope where a function is called are one more argument, a list of
entries, newest first, ending in `#evnone`, a constructor of the roles of
`cut_rt::roles::evidence`:

```text
#ev(key: sym, clause: ref, target: ref, rest: ref)    an ordinary clause
#evt(key: sym, clause: ref, target: ref, rest: ref)   a tail-resumptive clause
#evnone                                               no handlers
```

`key` is the operation's symbol, `clause` the clause as an object, `target`
a cell holding where the handle's value goes. `handle` makes an object of
each clause and an entry for it, and runs its body under the longer list,
answering a continuation that reads the target and runs the `return` clause.
`perform` walks the list (a jump to a block of the program's) to the first
entry with its key and enters the clause with the arguments, a resumption,
and what the target holds. The resumption is a function: called with a value
and a continuation, it makes that continuation the target and goes on from
the `perform` (so handlers are deep). An operation no entry answers is the
world's, by the `native` table (`native E.op`), and stops if the table binds
it to nothing.

How continuations are kept depends on the effect (`docs/CUT.md`, "How the
lowering chooses"):

- In a program with a `@many` operation, the effects that may be resumed more
  than once, and those handled beside them, keep their continuations on the
  heap as objects: resuming twice is invoking an object twice.
- Every other effect is lowered with **segments**: a handled body runs on a
  stack segment of its own (`enter`); a tail-resumptive clause is a plain call
  where the operation is performed; any other clause is given its
  continuation by cutting the segments between the `perform` and the handler
  off (`detach`), and the resumption puts them back (`reattach`). Such a
  resumption is checked to be called once (`once`, `takeOnce`), unless the
  front end proved it is: a second call stops.

Requirement 17.8.2 binds both ways: neither may change the outcome. Glade
keeps segments as heap chunks of frames (§15.4.1), Silo as native stack
segments (§16.4); the machine keeps everything on the heap.

### 17.8.4 Top-level values

A top-level value (`val`, §14.13.2) becomes a definition that asks whether
its place in the globals is filled (`globalReady(i)`), answers what is there
if it is (`globalGet(i)`), and otherwise computes the value, keeps it
(`globalSet(i, v)`) and answers it; a value that is a function written out
has no place and is made where it is read. The `#start` block computes, in
the order the program writes them, the values that might perform an effect,
so that a value's effects happen once, when the program starts (§14.13.2);
the rest are made when first read, which no program can tell from their
being made at the start. A thread has globals of its own.

## 17.9 What Glade and Silo do with AxCut (informative)

- **Glade** compiles AxCut to its register bytecode: a block's parameters are
  its registers, a `substitute` is moves, a `jump` a branch, an `invoke` an
  indirect branch through the object's method table, a `frames` object a
  frame on the thread's stack of heap chunks (§15.4, §15.5). The JIT and the
  ahead-of-time compiler compile the bytecode; Requirement 15.4.1 says that
  none of this is observable.
- **Silo** makes the linear form (§17.7) and emits LLVM IR: every block and
  method an LLVM function (`ghccc`, `tailcc` on AArch64), jumps and invokes
  tail calls, a `frames` object the native stack, counts per block, reuse in
  place (§16.4).

## 17.10 The printed form (informative)

`glade emit axcut FILE`, `silo emit axcut FILE` and `glade run` with
`IDYLL_DUMP_AXCUT` set print each definition of `lower(P)` as a line `--
name (Ln)` and then its block, names written `v` and their number, a block
as its parameters and its body, `let`, `new` and an `extern` with one
continuation one line each followed by what comes next at the same
indentation (`axcut::print`):

```text
-- idyll:App/double (L0)
(v0, v1, v2) =>
  extern Add(v0, v0) -> (v3, v0, v1, v2);
  substitute [v1, v3] in (v1, v3)
    invoke v1#0
```

The last parameter of each definition is the evidence. This form is not a
contract (§17.1.2).

## 17.11 How AxCut is checked

**Note.** Idyll's `idyll-eval/tests/axcut.rs` holds what Glade and Silo are
handed to this chapter, on every program of the compiler's test corpora,
every entry of the tutorial's sessions and every conformance program that
runs (about 1,200 programs today):

- each is lowered by `cut::lower::executable` and held to §17.4 by a second
  implementation of its rules, written from this chapter
  (`idyll-eval/tests/support/axcut_rules.rs`, `well_formed`);
- its linear form, made by Silo's `linear::program`, is held to §17.7.3
  (`axcut_rules::linear`), in the blocks that can run;
- a test breaks a program that holds by hand (a selection one too many, an
  erase or a share left out) and checks the rules find it;
- for the conformance programs of chapters 14 and 17, the AxCut `glade emit
  axcut` and `silo emit axcut` print is compared with the back end's own,
  when the installed runtimes are of the commits the tests pin.

`idyll-eval/tests/machines.rs` runs the machine of §17.6 (`axcut::machine`)
on the same corpora and on the conformance programs, and holds its answer to
the reference interpreter's (Requirement 17.8.2). The programs of
`conformance/17-axcut/` exercise the rules this chapter names, on the
reference interpreter, Glade and Silo.

**Not checked by any test today:** Requirement 17.8.3 (the machine ignores
the tables, so a frame invoked twice or a `pure` block that captures would go
unnoticed until Glade or Silo misbehaved), Requirement 17.7.5's erasure
(item 2), and AX-Enter's count of an arm's fields and a method's arguments
beyond what the machine checks while it runs [D-17.5].

## 17.12 Divergences

Where the back end's code and documents and this chapter disagree, it is
recorded in [divergences/17.md](divergences/17.md):

- D-17.1: the crate calls `sym` `Rep::Str`, and documents it as a `String`;
- D-17.2: the machine's documentation is out of date (definitions
  re-evaluated at every reference; transitions for effects);
- D-17.3: the machine performs few of the world's operations;
- D-17.4: the machine takes a default arm, or the true branch, where this
  chapter is stuck;
- D-17.5: the program carries no arities, so arms and methods are held to
  them only while it runs;
- D-17.6: Glade's `docs/CUT.md` calls AxCut linear;
- D-17.7: the lowering gives `()` for an erased value where a binder of
  another representation takes it.

## 17.13 Sources

- Glade's repository at commit 2b51d74 (what Glade 0.1.0-nightly of
  2026-12-29 and Silo's pinned back end are built from):
  `crates/axcut/src/lib.rs` (`Statement`, `Extern`, `Rep`, `Program` and its
  tables, `still_used`), `machine.rs` (the machine: `step`, `enter`,
  `invoke`, `extern_op`, `check`, `described`, `is_falsey`, `Machine::prim`),
  `describe.rs` (`close`, `transfer`), `print.rs`;
  `crates/cut/src/lower.rs` (`executable`, `optimized`, `debuggable`,
  `lowered`, `Lower::rep`, `lazily`, `started`, the evidence, `Enter`,
  `Detach`, `Reattach`, `Once`, `TakeOnce`), `crates/cut-rt/src/desc.rs`,
  `roles.rs` (`evidence`), `lib.rs` (`Prim::arity`, `Lit`);
  `crates/glade-cli/src/cut.rs` (`lowered`, `emitted`); `docs/CUT.md`
  ("Two IRs", "How the lowering chooses", "AxCut: the lower IR", "Evidence").
- Silo's repository at commit 4121e10: `crates/silo-llvm/src/linear.rs`
  (`L`, `LBlock`, `SwitchArm`, `program`, `Pass::stmt`, `live`, `consume`,
  `counted`, `chain`, `holding`, `borrowed_switch`, `drop_reuse`, `place`,
  `packs`, `is_token`), `emit.rs` (`consumes`), `crates/silo-cli/src/cut.rs`;
  `docs/SILO.md` ("Values", "Linearity", "Reuse", "Borrowing", "Frames are
  the native stack", "Effects: stack segments").
- Schuster, Müller, Ostermann and Brachthäuser, *Compiling Classical Sequent
  Calculus to Stock Hardware: The Duality of Compilation*, OOPSLA 2025, and
  its artifact (`Syntax.idr`, `Semantics.idr`, `Coder.idr`).
- Checked by running: `idyll-eval/tests/axcut.rs` and `tests/machines.rs` on
  the corpora and the conformance programs; `glade emit axcut` and `silo emit
  axcut` (glade 0.1.0-nightly 2026-12-29 2b51d74, silo 0.1.1-nightly
  2026-12-29 4121e10) on the programs of `conformance/14-cut/` and
  `conformance/17-axcut/`; the programs of `conformance/17-axcut/` on both
  runtimes.
