# 14. Cut: the intermediate language the runtimes take

**Status: draft.** This chapter says what *Cut* is: the text an Idyll
implementation hands a runtime, what makes a text of Cut well formed, what
the lowering of a checked Idyll program to Cut guarantees, and what a runtime
must do with every primitive, every operation of the world and every way a
program can end. Chapters 15 and 16 say what is particular to each of
Idyll's two runtimes, Glade and Silo.

What a Cut *program computes*, step by step, is not given here: it is fixed
by the small-step dynamic semantics of chapter 12 on Core, through the
agreement requirement of §14.16.1. §14.17 relates the two.

## 14.1 Overview

### 14.1.1 Where Cut sits

An Idyll program is checked (chapters 2–11, 13), elaborated to Core (§6), and
then *lowered* to Cut. A runtime is a separate program that reads the Cut as
text and runs it, or compiles it to an executable or a library:

```text
source ──check, elaborate──▶ Core ──lower (§14.8)──▶ Cut text ──▶ glade (§15) or silo (§16)
```

Cut is a sequent calculus in the style of λμμ̃ and Sequent Core: a term is a
*producer* (it makes a value), a *consumer* (it takes one) or a *statement*
(a producer meeting a consumer, which does not return). Cut has no types
other than *representations* (§14.4): how many bits a value is and whether a
collector follows it. Cut has no source types, no modules, no implicit
arguments and nothing erased.

Two parties use this chapter:

- a **front end** (a compiler of Idyll: the Rust compiler in `compiler/`, the
  bootstrap in `IdyllBoot/`) *produces* Cut, and must produce only text that
  is well formed in the sense of §14.6 and that keeps the guarantees of §14.8;
- a **runtime** (§15, §16) *consumes* Cut, and must accept every well-formed
  program of the version it reads (§14.18), and run it so that its
  observable outcome is the one the specification gives (§14.16).

Cut is also a contract between Idyll and the back end Glade and Silo share
(the crates `cut`, `axcut` and `cut-rt` in Glade's repository), which another
language's front end could use. This chapter specifies Cut *as Idyll uses
it*. Where the back end's own document (`docs/CUT.md` in Glade's repository)
describes more, such as records, that is noted as such and is not required
of an Idyll front end. The lower IR Glade and Silo compile Cut through,
AxCut, is defined in chapter 17, which binds those two runtimes only: what
this chapter requires of a runtime does not depend on it.

### 14.1.2 Notation

Grammar is in the EBNF of §1.4. In addition, `list⟨x⟩` abbreviates
`( x ( ',' x )* ','? )?`: zero or more `x` separated by commas, with an
optional trailing comma. `semis⟨x⟩` is the same with `;`. Representations are
written ρ, σ; representation variables α, β; symbols f, g, K, E; value
variables x, y; continuation variables k, j.

### 14.1.3 Observable outcome

The **observable outcome** of running a program (used throughout this
chapter and in §15, §16) is the triple of:

1. the bytes written to standard output, in order;
2. the bytes written to standard error by the program itself (by
   `Console.writeError`, `Log.logAt`, an `abort`), in order, and the
   order of these relative to standard output where both reach one
   destination (but see §14.11.4);
3. how the program ended (§14.11): it *returned* (with its answer, for a
   program whose `answer` is `str`), it *exited* with a status, it was
   *stopped* by an error of its own, or it *did not end*.

What the world answers (the clock, random numbers, the file system, the
environment) is part of the input, not the outcome: §14.16 says how two
runs that were given different answers are compared.

### 14.1.4 Conformance programs of this chapter

The programs in `conformance/14-cut/` use the header lines of §1.5, and two
more for programs that end otherwise than by returning (§14.11.1):

```text
-- expect: stop          (stopped by an error of its own: status 1, a message on
                          standard error whose wording is not checked)
-- expect: exit 3        (exited with this status)
```

Either may be followed by `-- | ` lines: what the program printed on
standard output before it ended. Each program is run on Glade (`idyll run`)
and on Silo (as a package's `src/Main.idl`, `idyll run --release`); for a
`value`, Silo's run shows the value without its type.

## 14.2 The text

### 14.2.1 Characters and comments

A Cut program is a sequence of Unicode scalar values, read as UTF-8. White
space (any character Unicode calls white space) separates tokens and is
otherwise ignored. `--` starts a comment that runs to the end of the line;
it is white space. There is no layout rule: punctuation delimits everything.

### 14.2.2 Tokens

```ebnf
token     ::= IDENT | SYMBOL | INT | FLOAT | STRING | CHAR | REPVAR | HASHNAME
            | 'μ' | 'μ̃' | PUNCT
IDENT     ::= ( LETTER | '_' IDCHAR ) IDCHAR*
IDCHAR    ::= LETTER | DIGIT | '_'
LETTER    ::= 'A' .. 'Z' | 'a' .. 'z'
DIGIT     ::= '0' .. '9'
INT       ::= DIGIT+
FLOAT     ::= DIGIT+ '.' DIGIT+ ( ( 'e' | 'E' ) ( '+' | '-' )? DIGIT+ )?
STRING    ::= '"' ( STRCHAR | ESCAPE )* '"'
STRCHAR   ::= any character but '"' and '\'
ESCAPE    ::= '\n' | '\t' | '\r' | '\0' | '\"' | '\''  | '\\' | '\u{' HEX+ '}'
CHAR      ::= "'" ( any character but '\' | ESCAPE ) "'"
REPVAR    ::= "'" IDCHAR+                 -- a quote that does not close: 'a
HASHNAME  ::= '#' LETTER IDCHAR*           -- only '#tuple' is used
PUNCT     ::= '=>' | '->' | '<' | '>' | '|' | ';' | ',' | '(' | ')' | '{' | '}'
            | '[' | ']' | '=' | ':' | '.' | '@' | '!' | '-' | '_'
```

`μ̃` is the letter μ (U+03BC) followed by the combining tilde U+0303; `μ`
alone is U+03BC.

The lexer takes the longest token at each point, with these rules where two
tokens could start alike:

- **A symbol is told from a binder by spelling.** An identifier immediately
  followed by `:` and then, with no space, a package name and a `/` is a
  `SYMBOL` (§14.2.3). `n: i64` is an identifier, a `:` and a representation.
- **A character is told from a representation variable by its closing
  quote.** `'c'` and `'\n'` are `CHAR`s; `'a` with no closing quote is a
  `REPVAR`.
- **A number has no sign.** `-` is punctuation; a negative literal is `-`
  followed by an `INT` or `FLOAT` (§14.3.6). An `INT` must be at most
  2⁶³, which is there for `-9223372036854775808`; a front end must not write
  2⁶³ other than after `-` (the reader takes it as −2⁶³).
- **`_`** alone is punctuation (a default arm, §14.3.7); followed by an
  identifier character it starts an `IDENT`.

`\u{H}` stands for the character whose code point is the hexadecimal `H`; it
must be a Unicode scalar value. Any other backslash sequence is an error.

There is no literal for an infinite float or a NaN: a program that needs one
computes it (`divF(1.0, 0.0)`). (The Rust front end writes `inf`, `-inf` and
`NaN` for such a constant, which no runtime reads [D-14.8].) The Rust front
end's own reader of Cut, used by its tests, reads a different language from
the runtimes' [D-14.2]; this section is the runtimes' reader, which is
normative.

### 14.2.3 Symbols

Every definition, top-level value, data type, constructor, effect and
operation is named by a **symbol**: a flat, globally unique name. Cut has no
namespaces.

```ebnf
SYMBOL    ::= LANG ':' PACKAGE '/' SEGMENT ( '.' SEGMENT )*
LANG      ::= IDENT                           -- 'idyll' for every Idyll symbol
PACKAGE   ::= PKGCHAR+
PKGCHAR   ::= LETTER | DIGIT | '_' | '@' | '.' | '-' | '+' | ':'
SEGMENT   ::= IDCHAR+ | STRING
```

`/` ends the package, so a version's dots and hyphens are never mistaken for
the path (`idyll:Json@1.2.0-alpha.1/parse`). A `.` continues the path only
when a segment follows it. A segment that is not made of identifier
characters (an operator, `::`, a name with a prime) is written as a string:
`idyll:Prelude/List."::"`, `idyll:Prelude/Nat."x'"`.

An Idyll front end writes symbols as follows:

- `LANG` is `idyll`;
- `PACKAGE` is the package's name, then `@` and its version for a package
  that has one (`App@0.1.0`); the prelude and the standard library have no
  version (`Prelude`, `Std`); an entry of the REPL is a package of its own,
  named with a `:` (`repl:3`); the program's entry definition is in the
  package `Main` (`idyll:Main/"#entry"`);
- the path is the module path, then the name; a constructor is named under
  its data type (`idyll:Prelude/Maybe.Just`), an operation under its effect
  (`idyll:Prelude/Console.writeOutput`);
- a name the front end makes itself starts with `#` and is therefore
  quoted: `"#entry"`, `"#any"`, `"#arrayToList"`, `"#generic1"`.

Two symbols are the same exactly when their language, package and segments
are equal.

## 14.3 The grammar of a program

### 14.3.1 Programs and declarations

```ebnf
program     ::= 'cut' INT decl*
decl        ::= entry | answer | export | source | data | roles | natives
              | effect | val | def
entry       ::= 'entry' SYMBOL
answer      ::= 'answer' ( 'none' | 'str' )
export      ::= 'export' STRING '=' SYMBOL '->' rep
source      ::= 'source' SYMBOL '=' STRING
```

The first two tokens are the **version line**, `cut` and the version (§14.18).
Declarations may come in any order; a program is *whole*: every symbol it
uses is declared or defined in the same text (nothing is linked).

- `entry f` names the definition that runs (§14.13). A program has at most
  one entry; if `entry` appears twice the last one counts.
- `answer` says what becomes of the entry's result: `none` (nothing is
  printed; the default) or `str` (the result is a string, and is written to
  standard output when the entry returns, with nothing after it).
- `export "name" = f -> ρ` makes definition `f` a function C may call by
  `name`, answering a value of representation ρ (§14.15.3).
- `source S = "path"` declares the file that the positions naming `S` are in
  (§14.3.9).

A program with at least one `export` is a *library* of its exports: it is
built as one, and its entry, if it has one, is not run (the Idyll front end
writes an entry for every program, exports or not). A program with neither
an entry nor an export has nothing to run and must be refused.

### 14.3.2 Representations

```ebnf
rep         ::= 'i64' | 'i8' | 'i16' | 'i32' | 'u8' | 'u16' | 'u32' | 'u64'
              | 'f64' | 'f32' | 'bool' | 'char' | 'unit' | 'sym' | 'str'
              | 'ptr' | 'desc' | 'any' | REPVAR
```

§14.4 says what each is.

### 14.3.3 Data, roles and native operations

```ebnf
data        ::= 'data' SYMBOL ( '<' REPVAR ( ',' REPVAR )* '>' )?
                '{' semis⟨ctor⟩ '}'
ctor        ::= ownname ( '(' list⟨rep⟩ ')' )?
ownname     ::= IDENT | STRING
roles       ::= 'roles' '{' ( rolename '=' SYMBOL ','? )* '}'
rolename    ::= IDENT ( '-' IDENT )*
natives     ::= 'native' '{' ( SYMBOL '=' IDENT '.' IDENT ','? )* '}'
```

A `data` declaration names a data type, its representation variables, and
its constructors in order, each with the representations of its fields. A
constructor's symbol is the type's symbol with the constructor's name as one
more segment. Within one program the constructors of a type are numbered from
0 in the order declared (their *tags*); a front end never writes a tag.

`roles` says which declared constructor plays each part the runtime builds or
recognises (§14.5.3). `native` binds an effect operation that the program may
leave unhandled to the runtime operation that performs it (§14.12): `E.op =
Console.writeOutput`.

### 14.3.4 Effects

```ebnf
effect      ::= 'effect' SYMBOL '{' semis⟨opdecl⟩ '}'
opdecl      ::= ( '@' 'many' )? ownname '(' list⟨rep⟩ ')' '->' rep
```

An effect declares its operations: each one's parameters' representations and
its result's. An operation marked `@many` may be resumed more than once
(§14.7).

### 14.3.5 Top-level values and definitions

```ebnf
val         ::= 'val' SYMBOL title? ':' rep '=' statement
def         ::= 'def' SYMBOL title? generics? params row? '=' statement
title       ::= '@' STRING
generics    ::= '<' ( genvar ( ( ',' | ';' ) genvar )* )? '>'
genvar      ::= REPVAR '=' IDENT                       -- 'a = d: carried by parameter d
              | IDENT ':' ( 'Effect' | 'ManyEffect' )  -- an effect variable
params      ::= '(' list⟨binder⟩ ( ';' list⟨cont⟩ )? ')'
cont        ::= IDENT ( ':' rep )?
binder      ::= IDENT ':' rep hint*
hint        ::= '@' STRING STRING?                     -- what the source calls it
              | '@' ( IDENT | INT | '.' )*             -- reserved: @once, @0..1
row         ::= '!' '{' ( SYMBOL ( ',' SYMBOL )* )? ( '|' IDENT ( ',' IDENT )* )? '}'
```

A `def` is a statement with parameters: values first, then continuations.
A continuation's representation, if written, is `ptr`; it may be left out.
`<'a = d>` says that the representation variable `'a` is told at run time by
the value parameter `d`, which must be a parameter of representation `desc`.
A `val` is computed once, before the entry runs (§14.13.2).

A hint `@"name" "type"` after a binder, and a `title` after a symbol or a
method name, say what the source calls it, for a debugger (§14.3.9). The
reserved hints (`@once`, `@0..1`) are read and ignored: a runtime may use
them and must not need them. `@many` is never a hint.

### 14.3.6 Statements and producers

```ebnf
statement   ::= position statement
              | '<' producer '|' consumer '>'                    -- a cut
              | SYMBOL args                                      -- call a def
              | 'prim' IDENT args                                -- a primitive
              | 'let' binder '=' producer 'in' statement
              | 'perform' SYMBOL args                            -- one continuation
              | 'error' STRING
              | handle
args        ::= '(' list⟨producer⟩ ( ';' list⟨consumer⟩ )? ')'

producer    ::= INT | FLOAT | '-' INT | '-' FLOAT | STRING | CHAR
              | 'true' | 'false' | 'unit'
              | 'desc' '(' rep ')'
              | SYMBOL ( '(' list⟨producer⟩ ')' )?               -- constructor or val
              | '#tuple' '(' list⟨producer⟩ ')'
              | '[' list⟨producer⟩ ']'                           -- an array
              | 'μ' IDENT '.' statement
              | 'cocase' '{' semis⟨method⟩ '}'
              | 'record' '{' list⟨IDENT '=' producer⟩ '}'        -- not written by Idyll
              | IDENT                                            -- a variable
method      ::= IDENT title? params row? '=>' statement
```

`- INT` is the negation of the integer, wrapping (so `-9223372036854775808` is
the least `i64`); `- FLOAT` the negation of the float. A `SYMBOL` written as a
producer is a **constructor** if the program declares a constructor of that
symbol, and a **top-level value** (`val`) otherwise; which is settled after
the whole program is read. A symbol applied to arguments must be a
constructor. A `def`'s symbol is never a producer: a front end that needs a
definition as a value wraps it in a `cocase` whose method calls it.

`μ k. s` is the value `s` gives to `k`. In the Cut an Idyll front end writes,
`μ` appears only directly in a cut, `<μ k. s | c>` (§14.6.3, rule C-Mu).

### 14.3.7 Consumers

```ebnf
consumer    ::= 'μ̃' binder '.' statement
              | 'halt'
              | 'case' '{' semis⟨arm⟩ '}'
              | IDENT args                                       -- call a method
              | IDENT                                            -- a continuation variable
arm         ::= ( SYMBOL | '#tuple' | '_' ) ( '(' list⟨binder⟩ ')' )? '=>' statement
```

`μ̃ x: ρ. s` binds the value it receives to `x`, then runs `s`. `halt` ends
the computation of a `val` or of the entry with the value it receives. A
`case` takes data apart, an arm per constructor; `#tuple(..)` is the pattern
of the IR's own tuple and `_` a default arm. `m(p, ..; c, ..)` calls method
`m` of the object it receives. An Idyll front end never writes `_` arms.

### 14.3.8 Handlers

```ebnf
handle      ::= 'handle' '{' ( clause ';'? )* 'return' params '=>' statement ';'? '}'
                'in' 'μ' IDENT '.' statement ';' consumer
clause      ::= SYMBOL params '=>' statement
```

A clause `E.op(x: ρ, ..; r: ptr, k: ptr) => s` binds the operation's
arguments, the *resumption* `r` and the continuation `k` where the handle's
value goes; its `params` must have exactly two continuations. The `return`
clause, `return(x: ρ; k: ptr) => s`, has exactly one value parameter and one
continuation. The body is `μ b. s`: `b` is the body's own continuation, which
passes what the body gives to the `return` clause. The final consumer is where
the handle's value goes; every clause binds it as its `k`. `perform
E.op(p, ..; c)` performs the operation and must have exactly one
continuation, which receives what the clause resumes with.

### 14.3.9 Positions and names

```ebnf
position    ::= '@' SYMBOL ':' INT '-' INT
```

`@S:a-b s` is the statement `s`, written at bytes `a` to `b` (both at most
2³² − 1) of the file the symbol `S` names. It does nothing. Every position
must name a file some `source` declares; a program may declare one source
more than once, but only with one path. Positions, titles and hints are for a
debugger (§15.8): a runtime building or running a program must compute the
same outcome with or without them (`cut::strip` removes them all before
anything else).

## 14.4 Representations

### 14.4.1 The representations

A value's **representation** is what a register holding it contains.
Representations are the only types Cut has.

| rep | what it is | Idyll type (§14.8.2) |
| --- | --- | --- |
| `i64` | a 64-bit two's-complement integer, wrapping | `Int` |
| `i8` `i16` `i32` | a signed integer of that width, wrapping at it | `Int8` `Int16` `Int32` |
| `u8` `u16` `u32` `u64` | an unsigned integer of that width, wrapping at it | `UInt8` .. `UInt64` |
| `f64` | an IEEE 754 binary64 | `Float` |
| `f32` | an IEEE 754 binary32 | `Float32` |
| `bool` | `false` or `true` | `Bool` |
| `char` | a Unicode scalar value | `Char` |
| `unit` | the one value of the unit type: no bits | `()`, and what is erased |
| `sym` | an interned name (an operation's key); never written by Idyll | — |
| `str` | an immutable UTF-8 string, on the heap | `String` |
| `ptr` | any other heap object: data, codata, an array, a tuple, a function, a continuation, a `Ref`, a task, a channel, a `TVar` | every other type |
| `desc` | a descriptor: a representation, as a run-time value | the descriptor of a type parameter |
| `'a` | a representation variable: whatever its descriptor says at run time | a type parameter |
| `any` | not known when compiled: boxed, and self-describing at run time | a type that computes (`Of b`) |

A sized integer is held as its low bits (§14.9.1). Nothing else is said of
how a runtime lays a value out; in particular whether a `bool`, a `char` or a
sized integer is tagged, boxed or a bare word is the runtime's.

### 14.4.2 Descriptors and representation variables

A definition generic over a representation takes it as a run-time value, its
**descriptor**, in a parameter of representation `desc`, and names the
variable and the parameter: `def f <'a = d> (d: desc, x: 'a; k: ptr) = ..`.
Inside `f` a value of representation `'a` is whatever `d` says. A call passes
a descriptor like any other argument: a constant `desc(ρ)` for a known
representation, or a descriptor variable it was given. A runtime may
specialise a definition for the constants it is called with; a definition
that is not specialised must still run, by reading the descriptor.

### 14.4.3 `any`

A value of representation `any` is boxed and says at run time what it is. In
Cut version 0 there is no box for a word: an `any` may hold only what is a box
already, a `ptr` or a `str` (or `unit`, which nothing looks at). A runtime
must refuse a program in which it can see a word (`i64`, a sized integer,
`f64`, `f32`, `bool`, `char`, `desc`) bound to a binder of `any` (§14.6.4)
[D-14.11].

### 14.4.4 Agreement of representations

The static checks of §14.6 and the guarantees of §14.8 use one relation
between representations.

**Judgment** ρ ⊑ σ, read "a value held as ρ may be given where σ is
wanted", is the least relation closed under these rules. Write *box* for the
set {`ptr`, `str`, `any`}.

$$
\dfrac{}{\rho \sqsubseteq \rho}\;\textsf{(C-Rep-Refl)}
\qquad
\dfrac{}{\mathsf{unit} \sqsubseteq \sigma}\;\textsf{(C-Rep-Unit)}
$$

$$
\dfrac{\rho \in \{\mathsf{ptr},\mathsf{str}\}}{\rho \sqsubseteq \mathsf{any}}\;\textsf{(C-Rep-Box)}
\qquad
\dfrac{\sigma \in \{\mathsf{ptr},\mathsf{str}\}}{\mathsf{any} \sqsubseteq \sigma}\;\textsf{(C-Rep-Unbox)}
$$

$$
\dfrac{\rho \in \{\mathsf{desc}\} \cup \mathit{box}}{\rho \sqsubseteq \mathsf{unit}}\;\textsf{(C-Rep-Erase)}
$$

C-Rep-Unit and C-Rep-Erase say that `()`, the one value nothing looks at,
goes anywhere, and that where `()` is wanted (an erased position) a pointer
or a descriptor may stand. C-Rep-Unbox is sound only because a `ptr` or `str`
in an `any` is itself (§14.4.3).

**Judgment** ρ ⊑ᶜ σ ("may be"), used where only what is *certainly* wrong is
refused:

$$
\dfrac{\rho \sqsubseteq \sigma}{\rho \sqsubseteq^{c} \sigma}\;\textsf{(C-May-Goes)}
\qquad
\dfrac{\rho = \alpha \;\vee\; \sigma = \alpha}{\rho \sqsubseteq^{c} \sigma}\;\textsf{(C-May-Var)}
$$

A value at a representation variable may be anything its descriptor says,
which the text does not show; so where either side is a variable nothing is
certainly wrong.

## 14.5 Names, declarations and the declaration table

### 14.5.1 The declaration table

A program **P** determines a table Δ_P with:

- for each constructor K of each `data` T⟨α⃗⟩: its field representations
  Δ(K) = (ρ₁, …, ρₙ), in which the αᵢ may occur;
- for each operation E.op: Δ(E.op) = ((ρ₁, …, ρₙ) → σ, many?), its kind
  (`@many` or not);
- for each `def` f: its representation variables with their descriptor
  parameters, its effect variables with their kinds, its value parameters
  (x₁ : ρ₁, …, xₙ : ρₙ), its continuations (k₁, …, kₘ), and its row;
- for each `val` v: its representation Δ(v);
- the roles, natives, exports and sources.

A front end must not write two declarations of one symbol in one program
(a repeated `source` with the same path excepted). A runtime is not required
to detect them, and what it does with them is unspecified: Glade and Silo
take the last `def`, and keep both constructors of a `data` [D-14.1].

### 14.5.2 Scope

In a `def`, the value parameters and continuation parameters are in scope in
its body. `let x: ρ = p in s` and `μ̃ x: ρ. s` bind `x` in `s`; `μ k. s`
binds `k` in `s`; a `case` arm binds its fields in its body; a method binds
its parameters and continuations in its body; a clause binds its parameters,
its resumption (a value of representation `ptr`) and its continuation in its
body; the `return` clause binds its parameter and continuation; `μ b.` binds
the body's continuation `b` in the body. A `val`'s body has no parameters, and
its result goes to `halt`.

**Cut has no local recursion.** Nothing refers to the definition it is in
except through its symbol, and a symbol names only a top-level `def` or
`val`. A front end lifts a recursive local definition to the top level (with
what it captures as extra parameters).

Names a front end binds should be unique in a program: the debugger (§15.8)
knows a binder by its name. The Idyll front end makes them unique by a
counter (`n_1`, `k_2`).

### 14.5.3 Roles

A runtime builds some values itself (what an operation of the world answers,
the program's arguments) and recognises some. Which declared constructor
plays each part is the program's to say, in `roles`:

| role | fields, in order | Idyll's constructor (§14.8.6) |
| --- | --- | --- |
| `none` | — | `Prelude/Maybe.Nothing` |
| `some` | the value | `Prelude/Maybe.Just` |
| `ok` | the value | `Prelude/Result.Ok` |
| `err` | the error (`str`) | `Prelude/Result.Err` |
| `nil` | — | `Prelude/List.Nil` |
| `cons` | the first element, the rest | `Prelude/List."::"` |
| `file-meta` | `isFile` `isDir` (bool) `len` (i64) `readonly` (bool) `modified` (i64) | `Prelude/FileMeta.FileMeta` |
| `vector-empty`, `vector-single`, `vector-full`, `vnode-leaf`, `vnode-branch` | see `docs/CUT.md` | not declared by Idyll |
| `false` | — | not declared by Idyll |
| `listener`, `stream` | a socket's handle | not declared by Idyll |

A program declares only the roles it uses. An operation that would build a
role the program does not declare stops the program (§14.11). A **sequence**
a runtime makes (`Process.argv`'s, `Fs.readDir`'s, `Net.resolve`'s) is a
vector if the program declares the vector roles and otherwise a plain array
of its elements; Idyll declares no vector roles, so every sequence an Idyll
program receives is an `Array`.

An **optional** answer is built with `none`/`some`, a **fallible** one with
`ok`/`err`, the error a `str` saying what went wrong (its wording is not
specified).

### 14.5.4 Positions, titles and hints

See §14.3.9. They name nothing a program computes with.

## 14.6 Well-formed Cut

A text of Cut is **well formed** when it reads by the grammar of §14.3 and
passes the checks of §14.6.1 and §14.6.2. A front end must write only
well-formed text. A runtime must refuse a text that fails §14.6.1, before it
runs any of it, saying why (§15.3, §16.3); it should refuse one that fails
§14.6.2 the same way, and what it does with one it does not refuse is
unspecified [D-14.13].

The checks of §14.6.3 are about representations. A runtime need not perform
them, and Glade and Silo do not (they take a value at its word, and a
program that breaks them may answer wrongly or crash). A **front end must
never produce** a program that breaks them: the Rust front end checks every
program it lowers against them (`idyllic_cut::check::certain`) and refuses
to hand a program that breaks them to a runtime, with "this is the compiler's
mistake, and not the program's". §14.6.4 is a check the back end makes;
§14.6.5 lists checks only the tests make.

### 14.6.1 Checks when a program is read

A runtime's reader must refuse, with a message:

1. **C-Read-Version.** A first line that is not `cut` and a version the reader
   reads (§14.18). The message says which version it found.
2. **C-Read-Source.** A position naming a file no `source` declares, or a
   `source` declared twice with two paths.
3. **C-Read-Applied.** A symbol applied to arguments as a producer that no `data`
   declares as a constructor.
4. **C-Read-Row.** A row that names an effect no `effect` declares (an effect with
   no operations has no declaration, and must be left out of rows), or a
   variable that is not an effect variable of the definition the row is in
   (a method's variables are those of the definition it is written in).
5. **C-Read-Prim.** A `prim` whose name is not a primitive of the runtime
   (§14.9). (A new primitive does not change Cut's version, since an old
   reader refuses its name.)
6. **C-Read-Arity.** A `perform` with other than one continuation; a clause with
   other than two continuations; a `return` clause with other than one value
   parameter and one continuation.
7. **C-Read-Whole.** A program with neither an `entry` nor an `export`.
8. **C-Read-Any.** A program in which a word is seen to be given to `any` (§14.6.4).

9. **C-Read-Mu.** A `μ k. s` where a value is wanted, other than directly in a cut
   or as the argument of a definition whose parameter says how it is
   represented: the back end's lowering does not take one, and refuses the
   program saying so. (An Idyll front end writes `μ` only directly in a cut.)

A runtime may refuse more than this only where §15 or §16 says so.

### 14.6.2 Scope and arity

(Glade and Silo refuse an unbound variable, a call of a symbol that is not
a definition, and a call with the wrong number of arguments; they do not
check a primitive's or a constructor's arity [D-14.13].)

Every variable a producer, consumer or statement uses is bound (§14.5.2);
every `prim` is given as many values and continuations as §14.9 says it
takes; every call `f(p⃗; c⃗)` gives `f` exactly as many values and
continuations as it has parameters; every constructor applied is given as
many fields as it declares; every `perform` is given as many arguments as the
operation declares parameters; every `case` arm binds as many fields as its
constructor has; the entry names a `def` with no value parameters and one
continuation; every export names a `def` with one continuation and no
representation variables.

### 14.6.3 Representations agree

These rules state what `certain` checks. Their judgments are:

- Γ ⊢ p ⇒ ρ, read "in context Γ, producer p makes a value held as ρ";
- Γ; K ⊢ s ok, read "statement s is well represented";
- Γ; K ⊢ c ⇐ ρ, read "consumer c may be given a value held as ρ".

Γ maps value variables to representations. K maps continuation variables to
*destinations* δ ::= ρ (a binder of known representation) | ★ (the result
of the definition being checked, checked at its callers) | ? (somewhere not
seen from here: what a method gives back). The table Δ is fixed and left
implicit. θ ranges over substitutions of representations for representation
variables. A `val` of representation ρ is checked with `halt` taking ρ; a
`def` with its first continuation at ★, except the entry of a program whose
answer is `str`, whose continuation takes `str`.

**Producers.**

$$
\dfrac{x : \rho \in \Gamma}{\Gamma \vdash x \Rightarrow \rho}\;\textsf{(C-Var)}
\qquad
\dfrac{\Delta(v) = \rho}{\Gamma \vdash v \Rightarrow \rho}\;\textsf{(C-Val)}
$$

$$
\dfrac{}{\Gamma \vdash n \Rightarrow \mathsf{i64}}\;\textsf{(C-Int)}
\quad
\dfrac{}{\Gamma \vdash r \Rightarrow \mathsf{f64}}\;\textsf{(C-Float)}
\quad
\dfrac{}{\Gamma \vdash \texttt{"..."} \Rightarrow \mathsf{str}}\;\textsf{(C-Str)}
\quad
\dfrac{}{\Gamma \vdash \texttt{'c'} \Rightarrow \mathsf{char}}\;\textsf{(C-Char)}
$$

$$
\dfrac{b \in \{\texttt{true},\texttt{false}\}}{\Gamma \vdash b \Rightarrow \mathsf{bool}}\;\textsf{(C-Bool)}
\quad
\dfrac{}{\Gamma \vdash \texttt{unit} \Rightarrow \mathsf{unit}}\;\textsf{(C-Unit)}
\quad
\dfrac{}{\Gamma \vdash \texttt{desc}(\sigma) \Rightarrow \mathsf{desc}}\;\textsf{(C-Desc)}
$$

A literal is always held at its own representation: a sized integer or an
`f32` constant is made by a conversion primitive (§14.9.5).

$$
\dfrac{\Delta(K) = (\sigma_1,\dots,\sigma_n) \qquad
       \Gamma \vdash p_i \Rightarrow \rho_i \qquad
       \rho_i \sqsubseteq^{c} \sigma_i \;\text{ for each } \sigma_i \notin \mathit{RepVar} \qquad
       \rho_i \approx \rho_j \;\text{ whenever } \sigma_i = \sigma_j \in \mathit{RepVar}}
      {\Gamma \vdash K(p_1,\dots,p_n) \Rightarrow \mathsf{ptr}}
\;\textsf{(C-Con)}
$$

where ρ ≈ ρ′ ("alike") holds when ρ = ρ′, or both are in *box*, or one is
`unit` and the other in *box*, or either is a variable. Two fields of one
representation variable of one constructor of one value hold values of one
representation.

$$
\dfrac{\Gamma \vdash p_i \Rightarrow \rho_i \;\;(1 \le i \le n)}
      {\Gamma \vdash \texttt{\#tuple}(p_1,\dots,p_n) \Rightarrow \mathsf{ptr}}
\;\textsf{(C-Tuple)}
\qquad
\dfrac{\Gamma \vdash p_i \Rightarrow \rho_i \;\;(1 \le i \le n)}
      {\Gamma \vdash [p_1,\dots,p_n] \Rightarrow \mathsf{ptr}}
\;\textsf{(C-Array)}
$$

$$
\dfrac{\text{for each method } m(\vec{x} : \vec{\rho};\, \vec{k}) \Rightarrow s:\quad
       \Gamma, \vec{x} : \vec{\rho};\; K, \vec{k} : ? \vdash s \;\mathsf{ok}}
      {\Gamma \vdash \texttt{cocase}\,\{\dots\} \Rightarrow \mathsf{ptr}}
\;\textsf{(C-Cocase)}
$$

There is no rule for `μ k. s` as a producer: it is checked only as the left
side of a cut (C-Mu). Anywhere else, "a computation is where a value is
wanted", and the program is ill formed.

**Statements.**

$$
\dfrac{\Gamma; K, k : \delta(c) \vdash s \;\mathsf{ok} \qquad \Gamma; K \vdash c \text{ closed}}
      {\Gamma; K \vdash \langle \mu k.\, s \mid c \rangle \;\mathsf{ok}}
\;\textsf{(C-Mu)}
$$

where δ(c) is where `c` takes what it is given: the representation of the
binder of a `μ̃`; `ptr` for a `case` or a method call; the halt
representation for `halt`; K(j) for a variable j. "Γ; K ⊢ c closed" means
the statements inside `c` are well represented in Γ; K.

$$
\dfrac{\Gamma \vdash p \Rightarrow \rho \qquad \Gamma; K \vdash c \Leftarrow \rho}
      {\Gamma; K \vdash \langle p \mid c \rangle \;\mathsf{ok}}
\;\textsf{(C-Cut)}
\qquad
\dfrac{\Gamma \vdash p \Rightarrow \rho \qquad \rho \sqsubseteq^{c} \sigma \qquad \Gamma, x : \sigma; K \vdash s \;\mathsf{ok}}
      {\Gamma; K \vdash \texttt{let}\; x : \sigma = p \;\texttt{in}\; s \;\mathsf{ok}}
\;\textsf{(C-Let)}
$$

$$
\dfrac{\begin{array}{c}
       f : \langle \vec{\alpha} = \vec{d} \rangle (x_1 : \sigma_1, \dots, x_n : \sigma_n;\, k_1, \dots, k_m) \in \Delta \qquad
       \theta = [\alpha_i \mapsto \mathrm{told}(p_{j(i)})] \\
       \Gamma \vdash p_i \Rightarrow \rho_i \qquad \rho_i \sqsubseteq^{c} \theta\sigma_i \qquad
       \Gamma; K \vdash c_l \Leftarrow \mathrm{gives}(f, \theta)
       \end{array}}
      {\Gamma; K \vdash f(p_1,\dots,p_n;\, c_1,\dots,c_m) \;\mathsf{ok}}
\;\textsf{(C-Call)}
$$

where p_{j(i)} is the argument given for αᵢ's descriptor parameter, told(desc(ρ))
= ρ, told(d) = β for a descriptor variable d carrying β in the definition
being checked, and told of anything else is a fresh variable.
gives(f, θ) is what f is seen to give its continuation: θ of the
representations its body gives to its first continuation, through the calls
it ends with. In `certain` mode, gives is taken to be a fresh variable
(nothing is said of which of several ways f is taken), so the third
premise holds of any consumer; only `check` (§14.6.5) uses it.

$$
\dfrac{\Gamma \vdash p_i \Rightarrow \rho_i \qquad \mathrm{takes}(\mathit{op}, \vec{\rho}) \qquad
       \Gamma; K \vdash c_l \Leftarrow \mathrm{gives}(\mathit{op}, \vec{\rho}, |\vec{c}|)}
      {\Gamma; K \vdash \texttt{prim}\;\mathit{op}(p_1,\dots,p_n;\, c_1,\dots,c_m) \;\mathsf{ok}}
\;\textsf{(C-Prim)}
$$

takes and gives are the primitive's, by §14.9: for example `add` takes two
values held alike and gives the first's representation; `lt` gives `bool`;
`stringByteLength` takes a `str` and gives `i64`. A primitive given more
than one continuation is a *test*, and gives each of them `unit`. Where §14.9
says a primitive answers "whatever was stored" (`arrayGet`, `getRef`,
`stGetArray`), gives is a fresh variable.

$$
\dfrac{\Delta(E.\mathit{op}) = (\sigma_1,\dots,\sigma_n) \to \tau \qquad
       \Gamma \vdash p_i \Rightarrow \rho_i \qquad \rho_i \sqsubseteq^{c} \sigma_i \qquad
       \Gamma; K \vdash c \Leftarrow \tau}
      {\Gamma; K \vdash \texttt{perform}\; E.\mathit{op}(p_1,\dots,p_n;\, c) \;\mathsf{ok}}
\;\textsf{(C-Perform)}
$$

$$
\dfrac{\begin{array}{c}
       \text{for each clause } E.\mathit{op}(\vec{x} : \vec{\rho};\, r, k) \Rightarrow s_{\mathit{op}}:\;
       \Delta(E.\mathit{op}) = \vec{\sigma} \to \tau,\;\;
       \rho_i = \mathsf{unit} \vee \sigma_i \sqsubseteq^{c} \rho_i,\;\;
       \Gamma, \vec{x} : \vec{\rho}, r : \mathsf{ptr};\, K, k : \delta(c) \vdash s_{\mathit{op}} \;\mathsf{ok} \\
       \Gamma, y : \rho_y;\, K, k_r : \delta(c) \vdash s_r \;\mathsf{ok} \qquad
       \Gamma;\, K, b : \rho_y \vdash s \;\mathsf{ok} \qquad
       \Gamma; K \vdash c \text{ closed}
       \end{array}}
      {\Gamma; K \vdash \texttt{handle}\,\{\dots;\, \texttt{return}(y : \rho_y;\, k_r) \Rightarrow s_r\}\;\texttt{in}\;\mu b.\, s \,;\, c \;\mathsf{ok}}
\;\textsf{(C-Handle)}
$$

$$
\dfrac{}{\Gamma; K \vdash \texttt{error}\;\texttt{"..."} \;\mathsf{ok}}\;\textsf{(C-Error)}
\qquad
\dfrac{\Gamma; K \vdash s \;\mathsf{ok}}{\Gamma; K \vdash \texttt{@}S{:}a\texttt{-}b\; s \;\mathsf{ok}}\;\textsf{(C-At)}
$$

**Consumers.**

$$
\dfrac{K(k) = \sigma \qquad \rho \sqsubseteq^{c} \sigma}{\Gamma; K \vdash k \Leftarrow \rho}\;\textsf{(C-K-Known)}
\qquad
\dfrac{K(k) \in \{\star, ?\}}{\Gamma; K \vdash k \Leftarrow \rho}\;\textsf{(C-K-Other)}
$$

$$
\dfrac{\rho \sqsubseteq^{c} h}{\Gamma; K \vdash \texttt{halt} \Leftarrow \rho}\;\textsf{(C-Halt)}
\qquad
\dfrac{\rho \sqsubseteq^{c} \sigma \;\vee\; \mathrm{again}(\rho, \sigma) \qquad \Gamma, x : \sigma; K \vdash s \;\mathsf{ok}}
      {\Gamma; K \vdash \tilde{\mu} x : \sigma.\, s \Leftarrow \rho}\;\textsf{(C-MuTilde)}
$$

where h is the halt representation and again(ρ, σ) holds when the value cut
against the `μ̃` is a variable and ρ or σ is a representation variable:
binding a variable again is how the lowering says it knows more here of what
a representation variable is (in the alternative of a match that settles it).

$$
\dfrac{\rho \sqsubseteq^{c} \mathsf{ptr} \qquad
       \text{for each arm } K(\vec{x} : \vec{\rho}') \Rightarrow s:\;
       \Delta(K) = \vec{\sigma},\;
       \rho'_i \approx \sigma_i,\;
       \Gamma, \vec{x} : \vec{\rho}'; K \vdash s \;\mathsf{ok}}
      {\Gamma; K \vdash \texttt{case}\,\{\dots\} \Leftarrow \rho}
\;\textsf{(C-Case)}
$$

$$
\dfrac{\rho \sqsubseteq^{c} \mathsf{ptr} \qquad \Gamma \vdash p_i \Rightarrow \rho_i \qquad \Gamma; K \vdash c_l \Leftarrow \beta \;(\beta \text{ fresh})}
      {\Gamma; K \vdash m(p_1,\dots,p_n;\, c_1,\dots,c_k) \Leftarrow \rho}
\;\textsf{(C-Method)}
$$

What a method takes and gives is not written where it is called (every
function is a `ptr`), so C-Method checks only that what is called is a
pointer.

**Programs.**

$$
\dfrac{\begin{array}{c}
       \text{for each } \texttt{val}\; v : \rho = s:\; \cdot;\, \cdot \vdash_{h=\rho} s \;\mathsf{ok} \\
       \text{for each } \texttt{def}\; f\langle\dots\rangle(\vec{x} : \vec{\rho};\, k_1, \vec{k}) = s:\;
       \vec{x} : \vec{\rho};\; k_1 : \delta_f \vdash s \;\mathsf{ok}
       \end{array}}
      {\vdash P \;\mathsf{represented}}
\;\textsf{(C-Program)}
$$

with δ_f = `str` for the entry of a program whose answer is `str`, and ★
otherwise.

**Requirement 14.6.3.1.** For every program **P** an Idyll front end hands a
runtime, ⊢ **P** represented. (Rust front end: `idyllic_cut::check::certain`,
called by `lower::lower_with`; bootstrap: `IdyllBoot/src/Certain.idl`.) None
of these rules depends on whether the place is reached: in a place that is
not, the lowering has still said two things of one value.

### 14.6.4 Words given to `any`

The back end refuses a program in which a value of a word's representation
(any representation but `ptr`, `str`, `any`, `unit` and a variable) is seen
to be bound to a binder of `any`: by a `μ̃`, a `let`, a definition's
parameter, a constructor's field, an operation's parameter, or the parameter
of a method of an object made where it is called or bound to the variable it
is called through. It looks after specialising and inlining (§15.5), so a
program that is right as written may be refused as run; the Rust front end's
`copies` check (§14.6.5) looks for that case, and the lowering routes such a
value through a definition of its own, `"#any"`, which the back end does not
inline [D-14.11].

### 14.6.5 Checks only the tests make (informative)

**Note.** The Rust front end has more checkers, run over every program of the
corpora by its tests, which may report programs that are right:
`check::check` and `check::each_place` (the rules of §14.6.3 with ⊑ in place
of ⊑ᶜ, and gives(f, θ) taken from f's body), `flow` (which functions and
descriptors may reach each `apply` and each representation variable),
`copies` (§14.6.4, for every copy the back end could make), and `run` (a
machine that runs Cut and holds every binder, field and operation to its
declared representation as it runs, `idyllic_cut::run`). They are tools for
finding lowering mistakes and are not requirements on programs.

## 14.7 Effects in Cut

### 14.7.1 Operations, kinds and rows

An effect's operations are declared with their representations (§14.3.4). An
operation is resumed **at most once** unless it is marked `@many`. An effect
with a `@many` operation is of kind `ManyEffect`, any other of kind `Effect`,
and `Effect ≤ ManyEffect`: an effect of kind `Effect` may stand wherever a
`ManyEffect` is expected, never the reverse. A definition generic over
effects names its effect variables with their kinds (`<e: ManyEffect>`); the
default kind is `Effect`.

A definition or a method may state its **row**, `! {E₁, .., Eₙ | e₁, ..,
eₘ}`: what it can perform once it has its parameters (itself or through
anything it calls), minus what it handles itself. `! {}` performs nothing. A
missing row means *unknown*. A row is information for the lowering's choice
of how to implement effects (§15.5, §16.5); it does not change what a
program means. **Requirement 14.7.1.1.** A row an Idyll front end writes must
be *sound*: everything the code can perform is in it, or covered by one of
its variables. A runtime may rely on rows, and a wrong row is the front end's
error. The reference interpreter ignores rows.

### 14.7.2 Handling and performing

`handle { clauses } in μ b. s ; c` runs `s` under the handler: a `perform
E.op(p⃗; c′)` in `s` (or in anything `s` calls) reaches the innermost handle
with a clause for `E.op`, which runs with the arguments, the resumption `r`
(an object with one method, `apply`, whose invocation `<r | apply(v; k′)>`
continues the body from the `perform`, giving `v` to `c′`, and gives the
resumed body's eventual answer to `k′`), and its continuation `k` (where the
handle's value goes, that is `c`). A clause that does not resume gives its
answer to `k`. When the body gives a value, it goes to the `return` clause.
Handlers are **deep**: a resumed body runs under the same handler.

**Requirement 14.7.2.1.** A clause resumes an operation that is not `@many`
at most once. A front end checks this (§9), and a runtime may rely on it; a
runtime is not required to detect a second resumption, and what follows one
is unspecified. (Glade checks resumptions it cannot see are used once, at run
time, where the front end did not prove it.)

### 14.7.3 Operations no handler takes

A `perform` of an operation that no handler of the program answers is
performed by the runtime, as the runtime operation the program's `native`
table binds it to (§14.12). Its arguments are packed into the one value the
runtime operation takes: one argument as itself, several as a tuple. A
`perform` of an operation that is neither handled nor bound **stops** the
program where it is performed (`unhandled effect E.op`); a runtime must not
refuse the program for it before then, since the code may never run.

## 14.8 What lowering guarantees

This section says what Cut an Idyll front end must produce from a checked
program. It is what a runtime may assume, and what §14.16's agreement
requirement rests on.

### 14.8.1 Shape of the lowered program

1. Each top-level definition that is a function (has a parameter at run
   time) becomes a `def`; each other one becomes a `val` (§14.13.2). A
   top-level value is never a `def` without parameters.
2. The program's entry is the `def` `idyll:Main/"#entry"`, with no value
   parameters and one continuation. For a program run for its `main`, the
   entry calls `main` with `()` and its `answer` is `none`. For a program
   whose final expression is to be shown (the REPL, `idyll run` of a file
   with a trailing expression), the entry computes the expression, writes it
   out as the REPL shows it (§14.8.5) and its `answer` is `str`.
3. A recursive definition inside another is a `def` of its own, taking what
   it uses of where it was written as its first parameters.
4. What the program never uses (most of the prelude) is left out.
5. Data types, effects, roles and native bindings are declared for what the
   program uses, and only that.
6. A function value is a `cocase` with one method, `apply`, taking one
   argument and one continuation; a function that is only ever given two
   arguments at once may be an object whose method `apply2` takes both.
7. A program built to be debugged has positions and names (§14.3.9); every
   other program has none, and the two are the same program once those are
   removed.

### 14.8.2 Representations of types

Each binder's representation comes from its type:

| Idyll type | representation |
| --- | --- |
| `Int` | `i64` |
| `Int8` .. `Int32`, `UInt8` .. `UInt64` | `i8` .. `i32`, `u8` .. `u64` |
| `Float`, `Float32` | `f64`, `f32` |
| `Bool` | `bool` |
| `Char` | `char` |
| `String` | `str` |
| `()` | `unit` |
| a data type, a record, a tuple, a function type, a box `[r] A` of a non-word, `Array a`, `MArray a`, `Ref a`, `Task a`, `Channel a`, `TVar a`, `Compact a`, `Thunk a` | `ptr` |
| a type of natural numbers (§6.6.4: Std's `Nat`, or a program's own made like it) | `ptr`: a big integer, the number it counts |
| a type parameter `a` | a representation variable `'a`, carried by a descriptor parameter |
| a type that computes from a value (`Of b`, a type family applied to an unknown) | `any`, or a representation the lowering works out from a descriptor it passes |

A box's grade has done its work by the time a program is lowered: a box is a
heap object, `#tuple(v)`, or nothing, as the lowering chooses.

**Requirement 14.8.2.1 (natural numbers).** A value of a type of natural
numbers is held as the number it counts, a big integer that grows without
limit (§14.9.1), and never as its constructors: its zero is `toBig(0)` (a
top-level `val`, `#nat.zero`), its successor of `n` is `add(n, 1)`, and a
`case` on one is `eq(n, 0)` and `if`, the successor's field being `sub(n,
1)`. No `data` declaration is written for such a type. A literal at one,
`fromInt k` (§11), that checking computes to a number `k ≤ 1024` is
`toBig(k)`; a larger one calls its `fromInt`. What a program means is what it
was (Requirement 17.8.2): only how its numbers are held differs.

A recursive definition of either shape of §6.6.4 is lowered as a `def` that
takes one step, beside its body as written, the `def` named with `#counted`
after its own symbol: a definition down one argument calls that with zero
for the argument and adds the product; one down two at once computes the
smaller of the two, calls it with what is left of each, and adds that many.
`compiler/idyllic-cut/src/lower/nats.rs` is this lowering.

### 14.8.3 Erasure

**Requirement 14.8.3.1.** What has grade `0` is not computed. An argument
given to a parameter of grade `0` (every implicit type argument, every
proof) is not lowered, and a binder of grade `0` is no parameter; the one
exception is that a type parameter becomes a descriptor parameter and a type
argument a descriptor (§14.4.2), and a descriptor is never computed by
running the type's term with effects. A constructor's field of grade `0` is
not stored. A native's proofs (`arrayAt`'s) are not passed (§14.10).

### 14.8.4 Evaluation order

**Requirement 14.8.4.1.** The Cut a front end writes computes as Idyll's
call-by-value, left-to-right order says (§12; informally §14.17): a
function's arguments are computed before the call and in the order written;
a `let`'s value before its body; a constructor's fields left to right; a
scrutinee before its alternatives. In Cut this order is explicit: each
argument is computed into a variable (`μ̃ x.`) before the statement that uses
it.

### 14.8.5 The answer

A program whose `answer` is `str` writes its final value as the REPL does
(§12.5.4). A value whose type has an instance of the prelude's `Debug` is
written by it: the checker makes the program's expression `debug e`, with the
instance its search finds, and the text that computes is the answer, as it is
(`Just (Ok 3)`, `Point { x = 1, y = 2 }`, a `BigInt` in decimal,
`Map.fromList #[(1, "one")]`). The primitive types and the types of natural
numbers (§6.6.4) are not: they, and a value of a type with no instance, are
written by their constructors (numbers by §14.9.6, a natural number as the
number it counts in decimal, `55` and not `S (S (...))`, by `display` of the
big integer it is held as (Requirement 14.8.2.1), strings quoted,
constructors applied to their fields, a field in parentheses where it is an
application itself, a list (a type whose constructors are `Nil` and `::`) as
its literal, `#[1, 2]` and `#[]`, arrays as `#[a; b]`, `#[a;]` and `#[;]`, a
function or a type as nothing). That text is made by Idyll code the lowering
adds (`show.rs`), or by the instance, not by the runtime's `show` primitive,
so it is the same on every runtime. A front end may put a mark before the
answer and before exiting (§14.13.5).

### 14.8.6 Roles, natives and the operations of the world

The Idyll front end declares the roles of §14.5.3 for the prelude's
`Maybe`, `Result`, `List` and `FileMeta`, and binds the prelude's world
operations to the runtime's (§14.12.2). The prelude's `Stm` operations
(`retrySignal`, `conflictSignal`) are handled by `Std.Stm` and never bound.

### 14.8.7 Natives

Each `@native` operation (§14.10) is lowered to the runtime's primitive of
the same meaning, or, where the runtime has none, to a `def` of the program's
own built from primitives (`"#arrayToList"`, `"#marrayGet"`, ...).

### 14.8.8 A program that does not lower

A lowering may refuse a checked program it cannot lower yet ("... is not
lowered yet"), with an error; it must not hand a runtime a program it knows
to be wrong. A front end that finds ⊢ P represented false (§14.6.3) refuses
P with "this is the compiler's mistake, and not the program's"; such a
refusal is a bug in the front end, never a property of the source program.

## 14.9 Primitives

`prim op(p⃗; c⃗)` runs the primitive `op`. A primitive's name in Cut is its
name in the back end's list (`cut_rt::Prim`) with its first letter in lower
case (`Prim::ArrayLen` is `arrayLen`), a conversion to a sized integer is
named for its type (`toInt8`, `toUInt64`), and `if` branches on a `bool`.

**Continuations.** Most primitives take one continuation, which receives the
result. A **test** takes two, *false first*, and gives each `unit`:

```text
prim if(b; c_false, c_true)            branch on a bool
prim lt(x, y; c_false, c_true)         a comparison, branched on
prim lt(x, y; c)                       the same comparison, as a bool to c
```

A comparison (`eq`, `ne`, `lt`, `gt`, `le`, `ge`, and the float tests) may be
used either way.

**Representations of results.** A primitive's answer given straight to a
continuation variable has no representation written; where §14.9 says what a
primitive answers that is its representation, and where the answer is
"whatever was stored" (`arrayGet`, `getRef`, `stGetArray`) it is taken to
be `ptr`, which it is only if what was stored is. A front end must bind any
other such answer at its representation first: `prim arrayGet(xs, i; μ̃ x:
'a. ..)`.

**Errors.** Where this section says an operation *stops*, the program stops
with an error of its own (§14.11.2); the message given is informative.

The tables give each primitive's arguments → result, by representation (`n`
is any integer representation: `i64` or a sized one, the same for every `n`
in a row; `f` is `f64` or `f32`, likewise; `a` is any representation).

### 14.9.1 Integer arithmetic

Every integer primitive takes integers of one representation. A sized
integer is held as its low bits; the number it stands for is those bits read
in two's complement for `i8`..`i32` and as unsigned for `u8`..`u64` (and
`i64` is two's complement). Arithmetic is on the numbers, and the result is
wrapped to the width: its low bits are kept.

| prim | takes → gives | meaning |
| --- | --- | --- |
| `add` `sub` `mul` | n, n → n | x+y, x−y, x·y, wrapped to the width |
| `div` | n, n → n | x/y **rounded toward zero**, wrapped; **stops** if y = 0 ("division by zero") |
| `mod` | n, n → n | x − y·(x div y): the remainder of that division, **with the dividend's sign**; **stops** if y = 0 ("modulo by zero") |
| `neg` | n → n | −x wrapped; never written by Idyll |
| `pow` | n, n → n | x^y wrapped; y must fit in 32 unsigned bits, else stops; never written by Idyll |

A **big integer** is a `ptr` to an integer that grows without limit. `add`,
`sub`, `mul`, `div`, `mod`, `eq` and `lt` take two big integers, or a big
integer and an `i64` after it, which is taken as the number it is; the answer
is a big integer (a test's, a `bool`) and is never wrapped. Idyll writes them
for the natural numbers (Requirement 14.8.2.1), always with a big integer
first. A runtime may hold a small one however it likes: Glade and Silo hold
one that fits in a word in the word, allocating nothing (§15.5, §16.4).

So for `i64`: `9223372036854775807 + 1 = −9223372036854775808`;
`MIN div −1 = MIN` and `MIN mod −1 = 0` (the wrapped answers, never an error
and never undefined); `−7 div 2 = −3`, `−7 mod 2 = −1`, `7 mod −2 = 1`. For
`u64`, division and remainder are of the unsigned numbers:
`(2⁶⁴−1) div 2 = 2⁶³−1`. A runtime must give these answers whatever its
machine's division instruction does (LLVM's `sdiv` of `MIN` by `−1` is
undefined; Silo tests for it).

### 14.9.2 Comparisons and equality

| prim | takes → gives | meaning |
| --- | --- | --- |
| `eq` `ne` | a, a → bool (or a test) | equality of two values of one representation: integers and characters by value, floats by IEEE equality (so NaN is not equal to itself), booleans, strings by their bytes; data, tuples and arrays structurally |
| `lt` `gt` `le` `ge` | n, n → bool (or a test) | the order of the numbers (unsigned representations compare as unsigned) |
| `ltF` `gtF` `leF` `geF` | f, f → bool (or a test) | IEEE comparisons: false whenever either is NaN |
| `if` | bool; c_false, c_true | the test of a boolean |

Idyll writes `eq` and `lt` on `Int`, `ge`, `gt`, `le`, `ne` for the
prelude's derived comparisons of `Int`, and `eq`/`lt`/`ltF` through the
numeric natives (§14.10.2); its equality of any other type is Idyll code.

### 14.9.3 Bits

| prim | takes → gives | meaning |
| --- | --- | --- |
| `bitAnd` `bitOr` `bitXor` | n, n → n | bitwise, at the width |
| `bitNot` | n → n | complement, at the width |
| `shl` | n, i64 → n | x shifted left by s mod w places (w the width: 8, 16, 32, 64), wrapped |
| `shr` | n, i64 → n | x shifted right by s mod w: arithmetic (sign-filling) for a signed representation, logical for an unsigned one |
| `ushr` | n, i64 → n | x shifted right by s mod w, filling with zeros, whatever the sign |
| `popCount` | n → i64 | the number of bits set in the width |

"s mod w" is the non-negative remainder: a negative or oversized amount is
taken modulo the width, never an error: `shl 1 64 = 1`, `shl 1 (−1) =
MIN`, `shr (−128 : Int8) 9 = −64`, `shl (1 : UInt8) 8 = 1`.

### 14.9.4 Floats

| prim | takes → gives | meaning |
| --- | --- | --- |
| `addF` `subF` `mulF` `divF` | f, f → f | IEEE 754 operations in the representation's format, rounding to nearest, ties to even; division by zero gives ±∞ or NaN, never an error |
| `ltF` `gtF` `leF` `geF` | f, f → bool | §14.9.2 |
| `floor` | f → i64 | the greatest integer ≤ x, as an `i64`; **stops** if x is NaN or ±∞ ("`floor` of a non-finite Float"); a finite x outside the range of `i64` gives the nearest `i64` (MIN or MAX) [D-14.4] |

No primitive raises an IEEE exception that a program can observe; NaN
payloads and the sign of a NaN are unspecified, and no primitive lets a
program observe them. `−0.0` and `0.0` are equal and print differently
(§14.9.6).

### 14.9.5 Conversions

| prim | takes → gives | meaning |
| --- | --- | --- |
| `toInt` | n → i64 | the number's low 64 bits, as an `i64` (a `u64` above 2⁶³−1 becomes negative; a big integer's low 64 bits in two's complement) |
| `toBig` | i64 → ptr | the `i64` as a big integer (§14.9.1) |
| `toInt8` .. `toUInt64` | n → the named width | the low bits of the number, read at that width: `toUInt8 (−1) = 255`, `toInt8 200 = −56` |
| `toFloat` | n → f64; f32 → f64 | the integer's number rounded to the nearest `f64` (ties to even); an `f32` exactly |
| `toFloat32` | f → f32 | an `f64` rounded to the nearest `f32` (ties to even; out of range gives ±∞) |
| `floor` | f → i64 | §14.9.4 |

### 14.9.6 Values as text

| prim | takes → gives | meaning |
| --- | --- | --- |
| `display` | a → str | a string as itself; a number as below; anything else as `show` writes it |
| `show` | a → str | the runtime's own writing of a value (a string in quotes); not used by Idyll for anything a program prints |
| `concatStrings` | ptr (an array of `str`) → str | the strings one after another |

**Numbers as text** (`display` of a number, which the numeric natives'
`Show` are, `floatShow`, `int8Show` and the rest, §14.10.2; `Int` is written
by the prelude's `showInt`, in Idyll, with the same result):

- an integer of any representation: its number in decimal, with `-` before
  a negative one and no other sign or padding (`-128`, `18446744073709551615`);
- a finite `f64` that is an integer: its exact decimal value, then `.0`
  (`2.0`, `-0.0`, `1000000000000000000000.0`, `1234567890123456774144.0`);
- any other finite `f64`: the shortest decimal string, with a `.` and no
  exponent, that reads back as the same `f64` (`0.1`, `0.30000000000000004`,
  `0.0000001`);
- infinities and NaN: `inf`, `-inf`, `NaN`;
- an `f32`: the same rules, with "shortest that reads back as the same
  `f32`" (`0.1`, `0.33333334`).

These are Rust's `{:.1}` and `{}` formats, which is what every engine uses
(`cut_rt::fmt_float`, `idyllic_builtins::num::fmt_float`).

### 14.9.7 Strings and characters

A string is a sequence of bytes that is valid UTF-8. Byte indices count
bytes; a character is a Unicode scalar value (U+0000–U+D7FF,
U+E000–U+10FFFF).

| prim | takes → gives | meaning |
| --- | --- | --- |
| `stringByteLength` | str → i64 | the number of bytes |
| `stringByteAt` | str, i64 → u8 | the byte at index i; **stops** if i < 0 or i ≥ the length |
| `stringSlice` | str, i64, i64 → str | the bytes [lo, hi), where lo = clamp(from, 0, n) and hi = clamp(to, lo, n); the bytes read as UTF-8 with each maximal invalid sequence (a character cut in two) replaced by U+FFFD |
| `stringCompare` | str, str → i64 | −1, 0 or 1 as the first sorts before, equal to, or after the second, comparing bytes (which for UTF-8 is the order of code points) |
| `stringIndexOf` | str, str, i64 → i64 | the least byte index j ≥ max(from, 0) at which the needle occurs; −1 if none, or if max(from, 0) > the length; an empty needle is found at max(from, 0) |
| `stringSplit` | str, str → ptr | the string cut at each occurrence of the separator; never written by Idyll |
| `stringToChars` | str → ptr | its characters, as an array of `char` |
| `charsToString` | ptr → str | an array of `char` as a string |
| `charCode` | char → i64 | the code point |
| `charFromCode` | i64 → char | the character of a code point; **stops** if it is not a Unicode scalar value (a surrogate, a negative number, above U+10FFFF) |

No primitive looks at grapheme clusters, case, or normalisation: those are
library code.

### 14.9.8 Bytes

| prim | takes → gives | meaning |
| --- | --- | --- |
| `stringToBytes` | str → ptr | the string's UTF-8 bytes, an array of `u8` |
| `bytesToString` | ptr → str | an array of `u8` read as UTF-8, each maximal invalid sequence replaced by U+FFFD |
| `bytesToHex` | ptr → str | two lower-case hex digits a byte, nothing between |
| `bytesFromHex` | str → ptr | an optional array of `u8`: `some` of the bytes of an even number of hex digits of either case, `none` for anything else |

### 14.9.9 Arrays

An array is a sequence of values of one representation, contiguous and
**persistent**: an operation that changes one gives a new array, and the old
one is unchanged for whoever holds it. A runtime may change an array in place
when nothing else can see it (by its reference count, §16.4), which no
program can tell.

| prim | takes → gives | meaning |
| --- | --- | --- |
| `[p, ..]` (a producer) | → ptr | an array of these elements |
| `arrayLen` | ptr → i64 | the number of elements |
| `arrayGet` | ptr, i64 → (what was stored) | the element at i; **stops** if i < 0 or i ≥ the length |
| `arrayGetOr` | a, ptr, i64 → a | the element at i, or the default if there is none |
| `arraySet` | ptr, i64, a → ptr | the array with the element at i replaced; **stops** if i is out of bounds |
| `arrayPush` | ptr, a → ptr | the array with one more element at the end |
| `arrayPop` | ptr → ptr | the array without its last element; **stops** if it is empty |
| `arraySlice` | ptr, i64, i64 → ptr | the elements [lo, hi), lo = clamp(from, 0, n), hi = clamp(to, lo, n) |
| `arrayConcat` | ptr, ptr → ptr | the elements of the first, then of the second |

**Mutable arrays** are the same arrays used linearly, written in place:

| prim | takes → gives | meaning |
| --- | --- | --- |
| `stNewArray` | i64, a → ptr | n copies of the value (n < 0 is 0); stops if there is no room |
| `stGetArray` | ptr, i64 → (what was stored) | the element at i; stops out of bounds |
| `stSetArray` | ptr, i64, a → unit | writes the element at i, in place; stops out of bounds |
| `stArrayLen` | ptr → i64 | its length, fixed when made |
| `stFreeze` | ptr → ptr | a persistent copy |
| `stThaw` | ptr → ptr | a mutable copy |

### 14.9.10 Cells, compact regions, hashing

| prim | takes → gives | meaning |
| --- | --- | --- |
| `newRef` | a → ptr | a new mutable cell holding the value |
| `getRef` | ptr → (what was stored) | what the cell holds |
| `setRef` | ptr, a → unit | puts the value in the cell; everything holding the cell sees it |
| `compact` | a → ptr | the value and all it reaches copied into a new region; **stops** if it reaches a `Ref`, a mutable array, a function or a continuation |
| `getCompact` | ptr → a | the value in the region, not copied |
| `compactAdd` | ptr, a → ptr | the value copied into the same region, sharing what is there already |
| `compactSize` | ptr → i64 | the bytes the region holds, as the runtime counts them [D-14.12] |
| `hash` | a → i64 | the runtimes' hash of a number, a string, a character or a boolean (`idyllic_builtins::hash`, `cut_rt::hash`): FxHash's mixing step per 64-bit word from a fixed start, a tag word before each kind of value, splitmix64's finaliser at the end; every engine gives the same `i64` for the same value (a `HashMap`'s order depends on it); equal integers hash alike whatever their width, and `0.0`, `-0.0` alike, and every NaN alike [D-14.10] |

### 14.9.11 Threads, channels and transactions

§14.14 says what these mean. All are runtime-only: the reference interpreter
performs none of them [D-14.9].

| prim | takes → gives |
| --- | --- |
| `threadSpawn` | desc, ptr (a function of `()`) → ptr (a task); the descriptor says how the thread's answer is held |
| `threadAwait` | ptr → (the task's answer) |
| `threadYield` | unit → unit |
| `threadCancel` | ptr → unit |
| `threadCancelled` | unit → bool |
| `threadDefer` | ptr (a function of `()`) → i64 (a key) |
| `threadTake` | i64, bool → ptr (an optional function) |
| `channelNew` | unit → ptr |
| `channelSend` | ptr, a → unit |
| `channelReceive` | ptr → (what was sent) |
| `stmNew` | a → ptr (a `TVar`) |
| `stmRead` | ptr → ptr (`some` of the value, or `none` on a conflict) |
| `stmWrite` | ptr, a → unit |
| `stmBegin` `stmWait` `stmNest` `stmMerge` `stmRollback` | unit → unit |
| `stmCommit` | unit → bool |

### 14.9.12 Stopping, and the back end's own

| prim | takes → gives | meaning |
| --- | --- | --- |
| `abort` | str; c → never | **stops** the program (in the first thread) or fails the thread (in another) with the message; never answers, so its continuation may have any representation; it is no effect, and no handler sees it |
| `select`, `extend` | records: not written by Idyll | reading a field a record does not have stops |
| `setField`, `once`, `takeOnce`, `enter`, `detach`, `reattach`, `globalReady`, `globalGet`, `globalSet`, `runSt`, `toBig`, `bitWidth`, `intAdd` .. `floatGe` | the back end's own | made by the back end's passes, never written by a front end |

The statement `error "message"` stops the program with the message; it is
for the back end's own use, and an Idyll front end writes it only where the
lowering left something it could not lower (§14.8.8).

## 14.10 Idyll's natives

A `@native` declaration (§5) names a type or an operation every runtime
implements. This section says what each native operation is in Cut.

### 14.10.1 Named natives

The natives are one flat table, named as below, and none is in the
prelude. A program reaches them through their modules, where each is
wrapped in a function named without the prefix (`Array.length` for
`arrayLen`, `String.byteOrStop` for `stringByteAt`, `Char.fromCode` for
`charFromCode`, `Bytes.toHex` for `bytesToHex`; `Std.Ref`'s natives are
named `new`, `get` and `set` already). The wrappers are ordinary
definitions and lower as any other; the table says what each native itself
becomes.

| native | Idyll type | Cut |
| --- | --- | --- |
| `arrayLen` | `{a} -> [0..1] Array a -> Int` | `arrayLen` |
| `arrayAt` | `{a} -> (xs : [0..1] Array a) -> (i : Int) -> [0] InBounds i (arrayLen xs) -> a` | `arrayGet`, the proof erased |
| `arrayGetOr` | `{a} -> [0..1] a -> [0..1] Array a -> Int -> a` | `arrayGetOr` |
| `arraySet` `arrayPush` `arrayPop` `arraySlice` `arrayConcat` | | the primitive of the same name |
| `arrayFromList`, `arrayToList` | `List a -> Array a`, `Array a -> List a` | a `def` of the program's (`"#arrayFromList"`, `"#arrayToList"`); a list written out is an array literal |
| `marrayNew` `marrayLen` `marrayGet` `marrayGetOr` `marraySet` `marrayFreeze` `marrayThaw` | `Std.Collections.Mut.Array` | `def`s of the program's over `stNewArray`, `stArrayLen`, `stGetArray`, `stSetArray`, `stFreeze`, `stThaw`; each read and write gives the array back in a pair |
| `new` `get` `set` (`Std.Ref`) | `! Mut` | `newRef`, `getRef`, `setRef` |
| `stringByteLength` `stringSlice` `stringCompare` `stringIndexOf` `stringToChars` `charsToString` `charCode` `charFromCode` | | the primitive of the same name |
| `stringByteAt` | `String -> Int -> Int` | a `def` over `stringByteAt`, its `u8` made an `Int` by `toInt` |
| `stringHash` `charHash` `boolHash` | `.. -> Int` | `hash` |
| `stringToBytes` `bytesToString` `bytesToHex` `bytesFromHex` | `Std.Bytes` | the primitive of the same name |
| `threadSpawn` | `{a} -> (() -> a ! Runtime) -> Task a ! Thread` | a `def` over `threadSpawn` with `a`'s descriptor |
| `threadAwait` `threadYield` `threadCancel` `threadCancelled` `threadDefer` `threadTake` `channelNew` `channelSend` `channelReceive` | `! Thread` | the primitive of the same name |
| `threadFail` | `{a} -> String -> a ! Thread` | `abort` |
| `stmNew` `stmNewNow` | `a -> TVar a ! Stm`, `.. ! Thread` | `stmNew` |
| `stmRead` `stmWrite` `stmBegin` `stmCommit` `stmWait` `stmNest` `stmMerge` `stmRollback` | | the primitive of the same name |
| `compact` `getCompact` `compactAdd` `compactSize` | `Std.Compact` | the primitive of the same name |
| `delay` `force` `fix` | `Std.Thunk` (§10) | `def`s of the program's |
| `ffiArg`, `ffiAnswerInt`, `ffiAnswerFloat`, `ffiAnswerText`, `envVar`, `processStatus`, `processStdout`, `processStderr` | `Std.Ffi`, `Std.Process` | `def`s that build or take apart the runtime's tuples |

The type natives (`Array`, `MArray`, `Ref`, `Task`, `Channel`, `TVar`,
`Compact`, `Thunk`, `FfiArg`, `FfiAnswer`, `EnvVar`, `ProcessOutput`) are
erased; their values are `ptr`.

### 14.10.2 Numeric natives

For each number type T (`Int`, the seven sized integers, `Float`,
`Float32`) and operation op the prelude declares a native `tOp`, named by the
type in lower case and the operation (`int8Add`, `uint64FromInt`,
`floatFloor`, `float32ToFloat`). Which exist, and the primitive each is:

| op | on | primitive |
| --- | --- | --- |
| `Add` `Sub` `Mul` `Div` | sized integers; floats | `add` `sub` `mul` `div`; `addF` `subF` `mulF` `divF` |
| `Mod` | sized integers | `mod` |
| `Eq` `Lt` | sized integers; floats | `eq` `lt`; `eq` `ltF` |
| `Show` | sized integers; floats | `display` |
| `ToInt` | sized integers | `toInt` |
| `FromInt` | sized integers | `toInt8` .. `toUInt64` |
| `ToFloat` | `Int`, sized integers, `Float32` | `toFloat` |
| `ToFloat32` | `Float` | `toFloat32` |
| `Floor` | `Float`, `Float32` | `floor` |
| `BitAnd` `BitOr` `BitXor` `BitNot` `Shl` `Shr` `Ushr` `PopCount` | `Int`, sized integers | the primitive of the same name |
| `Hash` | every number type | `hash` |

`Int`'s own arithmetic and comparison are Idyll's primitives (§7): `+`
`-` `*` `/` `%` `<` `==` on `Int` are `add` `sub` `mul` `div` `mod` `lt`
`eq`, and `++` on strings is `concatStrings` of the two.

## 14.11 How a program ends

### 14.11.1 The four endings

A run of a program ends in exactly one of these ways:

1. **It returns.** The entry gives its continuation a value (or `halt`
   receives it). If the program's `answer` is `str`, the value (a string) is
   written to standard output, with nothing after it. The process's status
   is 0. Before the process ends, standard output is flushed.
2. **It exits.** It performs `Process.exit n` (§14.12). The process ends at
   once with status n (but see [D-14.5]), standard output flushed first. A
   program that exits with status 1 has *exited*, not *stopped*.
3. **It is stopped** by an error of its own (§14.11.2). The message is
   written to standard error, as one line, and the process ends with status
   1. Standard output written before is kept and should be flushed before
   the message is written [D-15.3].
4. **It does not end.**

A runtime that cannot run a program at all (it does not read, it does not
lower, it does not build) says so on standard error with a line that starts
`error: ` and names the file, and ends with status 1 (§15.3, §16.3). That is
not an ending of the program: the program never ran.

### 14.11.2 Errors that stop a program

These stop the program (in the first thread; in another thread they fail
that thread, §14.14.1):

| what | message (informative) |
| --- | --- |
| `div` or `mod` by zero, at any integer representation | `division by zero`, `modulo by zero` |
| an index outside an array, or outside a string's bytes | `arrayGet: index 3 out of bounds (len 2)` |
| `arrayPop` of an empty array | `arrayPop: empty array` |
| `charFromCode` of a non-scalar | `charFromCode: 55296 is not a Unicode scalar value` |
| `floor` of NaN or ±∞ | `` `floor` of a non-finite Float: NaN `` |
| `compact` of something mutable or a function; a `Ref`, mutable array or continuation passed to another thread or stored in a `TVar` | `thread: cannot pass a Ref to another thread; threads share only immutable data` |
| `abort` (and so `Std.Exn.abort` unhandled, an index read through `Std.Collections.Array.getOrAbort`) | the message given |
| `Test.fail` | the message given |
| a deadlock: every thread waits and none can wake another | `deadlock: every thread is waiting on a channel or a thread that will never answer` |
| a cancelled thread's next operation (in that thread) | `cancelled` |
| an operation performed that is neither handled nor bound | `unhandled effect E.op` |
| an operation that would build a role the program does not declare | the runtime's |
| `Entropy.secureBytes` of a count below 0 or above 2²⁰ | the runtime's |
| `error "message"` | the message |

**Unspecified.** Exhausting memory or a stack, and what a runtime does then,
is not specified: a conforming runtime may stop the program (status 1 or
another), and must not report it as the program's answer. A runtime should
make deep non-tail recursion cheap (Glade keeps frames on the heap; Silo runs
`main` on a 1 GiB reserved stack and other threads on 256 MiB).

### 14.11.3 Exit status

The status of a process is:

| ending | status |
| --- | --- |
| returned | 0 |
| exited with n | n, for 0 ≤ n ≤ 255; otherwise see [D-14.5] |
| stopped | 1 |
| a runtime's own failure to run the program | 1 (with `error: `) |

### 14.11.4 Standard output and standard error

What `Console.writeOutput` writes goes to standard output, in order;
`Console.writeError` writes to standard error **after flushing what was
written to standard output** (so that where both reach one terminal, a
message about what was printed comes after it). A stop's message goes to
standard error the same way. A runtime may buffer standard output otherwise;
nothing else about interleaving with other processes is specified.

## 14.12 The world

### 14.12.1 Runtime operations

An operation of the world is performed when a program performs an effect
operation that no handler answers and the `native` table binds it (§14.7.3).
Each runtime operation takes one value (several are packed as a tuple, as
written `(a, b)`), and answers one. An *optional* answer is `none`/`some`, a
*fallible* one `ok`/`err` with a `str` error, a *sequence* an array (Idyll
declares no vector roles). The wording of an error string is not specified.

| operation | takes | answers, and does |
| --- | --- | --- |
| `Console.writeOutput` | str | unit; writes the string's bytes to standard output |
| `Console.writeError` | str | unit; flushes standard output, then writes to standard error |
| `Console.readLine` | unit | optional str: the next line of standard input without its line terminator (`\n`, or `\r\n`), or `none` at the end of input |
| `Console.readExact` | i64 | optional str: exactly n bytes of standard input (read as UTF-8, invalid sequences replaced), or `none` if the input ends first |
| `Console.rawMode` | bool | bool: whether the terminal could be put in (or out of) raw mode; `false` where there is none |
| `Console.readKey` | unit | (i64, str, i64): a key's code, its text, its modifiers (`cut_rt::terminal`) |
| `Console.terminalSize` | unit | (i64, i64): columns and rows |
| `Fs.readToString` | str (a path) | fallible str: the file's contents; an error if it is not valid UTF-8 |
| `Fs.readBytes` | str | fallible array of u8 |
| `Fs.writeString`, `Fs.appendString` | (str, str) | fallible unit; writes (appends, creating the file) the text |
| `Fs.writeBytes` | (str, ptr) | fallible unit |
| `Fs.removeFile`, `Fs.createDir`, `Fs.createDirAll`, `Fs.removeDir`, `Fs.removeDirAll` | str | fallible unit |
| `Fs.rename` | (str, str) | fallible unit |
| `Fs.copy` | (str, str) | fallible i64: the bytes copied |
| `Fs.readDir` | str | fallible sequence of str: the entries' names, not `.` or `..`, in an order the runtime chooses [D-14.6] |
| `Fs.metadata` | str | fallible `file-meta`: is a file, is a directory, length in bytes, read-only, modified (milliseconds since 1970-01-01 UTC, or 0 if unknown) |
| `Fs.exists`, `Fs.isFile`, `Fs.isDir` | str | bool |
| `Process.spawn` | a command | fallible (i64, str, str): the child's status (−1 if it was ended by a signal), its standard output and standard error, read as UTF-8 with invalid sequences replaced; its standard input empty |
| `Process.status` | a command | fallible i64: the status; the child writes to this program's own standard output and error, and reads its input |
| `Process.exit` | i64 | does not return: the program exits (§14.11.1) |
| `Process.currentPid` | unit | i64 |
| `Process.currentExe` | unit | str: the path of the running executable (on Glade, `glade`'s own) |
| `Process.currentDir` | unit | str |
| `Process.isTerminal` | i64 (0, 1 or 2) | bool: whether that standard stream is a terminal |
| `Process.argv` | unit | a sequence of str: the program's arguments, not including the program's own name (§14.13.4) |
| `Process.getEnv` | str | optional str |
| `Process.setEnv` | (str, str) | unit; does nothing for an empty name, or a name with `=` or NUL, or a value with NUL |
| `Process.removeEnv` | str | unit; likewise |
| `Process.covered` | bool | i64: how much of the program has been reached, for a fuzzer; 0 where the runtime does not count |
| `Process.ffi*` | see §14.15 | calls into C |
| `Random.nextInt`, `Random.nextSeed` | unit | i64: the next of a sequence of pseudo-random numbers |
| `Random.nextFloat` | unit | f64 in [0, 1) |
| `Random.intBetween` | (i64, i64) | i64 in [lo, hi), or lo if hi ≤ lo |
| `Time.now` | unit | i64: milliseconds since 1970-01-01 UTC |
| `Time.monotonic` | unit | i64: nanoseconds from an unspecified start, never decreasing within a run |
| `Time.sleep` | i64 | unit; waits at least that many milliseconds (none for n ≤ 0) |
| `Test.fail` | str | does not return: the program stops with the message (§14.11) |
| `Log.logAt` | (i64, str) | unit; writes a line to standard error if the level (0 debug, 1 info, 2 warn, 3 error) is at least the threshold `IDYLL_LOG` sets (`debug`, `info` (the default), `warn`, `error`, `off`); the line's format is not specified |
| `Net.tcpListen`, `Net.tcpConnect` | (str, i64) | fallible i64: a socket's handle |
| `Net.tcpAccept` | i64 | fallible (i64, str): a stream and its peer's address |
| `Net.tcpRead` | (i64, i64) | fallible array of u8, at most n bytes; empty at the end of the stream |
| `Net.tcpWrite` | (i64, ptr) | fallible i64: the bytes written |
| `Net.tcpClose` | i64 | unit |
| `Net.tcpTimeout` | (i64, i64) | fallible unit |
| `Net.tcpLocalPort` | i64 | fallible i64 |
| `Net.resolve` | str | fallible sequence of str: the host's addresses |
| `Net.tlsConnect`, `Net.tlsAccept` | (i64, str, str) | fallible i64: the session that takes the stream's place (`Std.Tls`) |
| `Entropy.secureBytes` | i64 | array of u8 from the operating system's secure generator; stops for a count below 0 or above 2²⁰ |

A *command* is (str, ptr, ptr, ptr): the program, a sequence of its
arguments, an optional directory to run it in, and a sequence of (str, str)
pairs to set in its environment. The program is found as the operating
system finds a program; no shell is involved.

**Randomness.** `Random`'s numbers are a SplitMix64 sequence; how it is
seeded is not specified (the runtimes seed it from the clock; the reference
interpreter's captured world from a constant), so no program's outcome may be
expected to depend on what they are (§14.16.2). A program that wants
repeatable numbers handles `Random` itself (`Std.Random.withSeed`).

### 14.12.2 Idyll's world operations

The prelude declares the world's effects (`Console`, `Fs`, `Process`,
`Random`, `Time`, `Test`, `Log`, `Net`, `Entropy`) and the Idyll front end
binds each operation a program may leave unhandled:

| prelude operation | runtime operation |
| --- | --- |
| `writeOutput`, `writeError`, `readLine`, `readExact`, `rawMode`, `readKey`, `terminalSize` | `Console.writeOutput`, `Console.writeError`, `Console.readLine`, `Console.readExact`, `Console.rawMode`, `Console.readKey`, `Console.terminalSize` |
| `readToString`, `readBytes`, `writeString`, `writeBytes`, `appendString`, `removeFile`, `createDir`, `createDirAll`, `removeDir`, `removeDirAll`, `rename`, `copy`, `exists`, `isFile`, `isDir`, `metadata` | `Fs.` the same name |
| `listDir` | `Fs.readDir` |
| `exit`, `currentPid`, `currentExe`, `currentDir`, `argv`, `getEnv`, `setEnv`, `removeEnv`, `isTerminal` | `Process.` the same name |
| `spawnCaptured`, `spawnInherited` | `Process.spawn`, `Process.status` |
| `ffiOpen` .. `ffiCall` | `Process.` the same name |
| `tcpListen` .. `tcpLocalPort`, `tlsConnect`, `tlsAccept` | `Net.` the same name |
| `netResolve` | `Net.resolve` |
| `nextInt`, `intBetween`, `nextSeed` | `Random.` the same name |
| `secureBytes` | `Entropy.secureBytes` |
| `now`, `monotonic`, `sleep` | `Time.` the same name |
| `fail` | `Test.fail` |
| `logAt` | `Log.logAt` |

The prelude's `Abort` effect is not bound: an `abort` the program does not
handle is handled by the entry, which writes the message with `writeError` and
exits with status 1. Its outcome is therefore *exited with 1* with the
message on standard error, which a driver reports as stopped (§14.13.5).

## 14.13 Running a program

### 14.13.1 Entry

`entry f` names the `def` that runs: one with no value parameters and one
continuation. A runtime runs `f` with a continuation that ends the program
(§14.11.1). It runs on the program's first thread, with no handlers.

### 14.13.2 Top-level values

**Requirement 14.13.2.1.** Every `val` is computed once, when the program
starts, before the entry runs, in the order the program lists them. A `val`'s
body gives its value to `halt`; that value is the val. A use of a val's symbol
reads the value and does not compute it again. A val may perform effects, and
they happen then, once. A runtime may instead compute a val that cannot
perform when it is first read, and may not compute at all a val nothing
reads: no program can tell. A front end lists vals so that each comes after
the vals it reads.

### 14.13.3 The answer

See §14.11.1, item 1. A program whose `answer` is `str` writes its answer
after everything it printed, with no newline after it.

### 14.13.4 Arguments

A runtime gives the program the arguments it was given after `--` (§15.3,
§16.3) as `Process.argv`, in order. An executable built by a runtime gives it
its own command-line arguments after its name.

### 14.13.5 What a driver relies on (Idyll's `idyll`)

**Note.** This describes how the `idyll` driver talks to a runtime
(`compiler/idyllic/src/runtime.rs`); it constrains a runtime only in the ways
§15.3 and §16.3 restate.

The driver writes the program's Cut to a file in a fresh private directory,
runs `glade run FILE [-- ARGS]` (or a Silo executable), in the directory
`idyll` runs in, with standard input inherited (or empty, for tests) and
standard output and error piped, and reads:

- standard output: what the program printed. For a program whose answer is
  shown, the lowering writes U+001E before the answer, and the driver takes
  what follows the *last* U+001E as the answer; for a program that exits of
  its own accord, the lowering writes U+001F as the last thing before
  exiting, and the driver takes a status with that mark as *exited*
  [D-14.7];
- the status and standard error: status 0 is *returned*; a status with the
  exit mark is *exited*; status 1 whose last non-blank line of standard
  error starts `error: ` and names the program's file is the runtime's own
  failure to run it; status 1 otherwise (its last line, with any `error: `
  removed, the reason) is *stopped*; any other status is *exited*.
- lines of standard error that are a runtime's account of a build (a line
  starting with spaces and then `Lowering`, `Linking`, `Reusing`,
  `Compiling`, `Finished` or `Building`) or of a profile are not the
  program's.

The executables are found as `IDYLL_GLADE` and `IDYLL_SILO` name them, else
by the file `idyll.glade` / `idyll.silo` beside `idyll` (its first line a
path), else beside `idyll`, else on `PATH`.

## 14.14 Threads, channels and transactions

The reference interpreter runs no thread, channel or transaction [D-14.9];
this section is the specification of what a runtime must provide for them.

### 14.14.1 Threads

- `threadSpawn(desc(ρ), f)` starts a green thread running `f ()`, whose
  answer has representation ρ, and answers its task. The thread begins with
  **no handlers** and the empty evidence: what it may perform is the
  runtime's operations and `abort`.
- **Nothing mutable is shared.** What reaches another thread (the function a
  thread is started with and what it captures, a message, a thread's answer)
  is a copy, with sharing inside it kept. A `Ref`, a mutable array or a
  continuation that would cross stops the sending thread ("thread: cannot
  pass .. to another thread"). A `Compact` crosses without being copied. A
  task, a channel and a `TVar` are handles and may be shared.
- `threadAwait(t)` waits for t to finish and answers a copy of its answer;
  if t failed, the awaiting thread fails with the same message.
- A failure in a thread other than the first (a stop of §14.11.2, `abort`)
  ends that thread only; the program goes on. A stop in the first thread
  ends the program (§14.11).
- `threadYield` lets other threads run.
- **Scheduling is not specified.** A runtime may run threads on many cores
  and preempt them; a program whose outcome depends on interleaving may have
  several outcomes, and every one of them is conforming.
- **Cancellation.** `threadCancel(t)` asks t to stop. t fails with
  `cancelled` at its next operation the runtime answers (a thread operation,
  or a world operation no handler of its own answers), at once if it is
  waiting in one, or, if it performs none, at a preemption point after some
  grace. `threadCancelled` answers whether this thread has been asked, and
  having been told yes, it is no longer ended at a preemption point.
  Cancelling a finished thread does nothing; cancelling twice is cancelling
  once. The failure is the runtime's, not an effect: no handler catches it.
- **Releases.** `threadDefer(g)` pushes g on the thread's release stack and
  answers its key; `threadTake(key, ran)` takes back the newest release
  whose key is at least the one given (`some g` or `none`) and holds
  cancellation off until a `threadTake` with `ran = true`. Releases still on
  the stack run, newest first, under no handlers, when the thread ends,
  however it ends (returning, failing, cancelled), before `await` sees the
  end; the first thread's run before the program ends.
- **Deadlock.** When every thread waits on a channel or a thread and none can
  wake another (a sleeper or a call into the world will wake), the program
  stops (§14.11.2).
- **Sockets** belong to the thread that opened them and are closed when it
  ends.

### 14.14.2 Channels

`channelNew` makes an unbounded first-in-first-out queue. `channelSend(ch,
v)` puts a copy of v at its end and never waits. `channelReceive(ch)`
answers the oldest value sent, waiting for one if there is none.

### 14.14.3 Transactions

`Std.Stm`'s `atomically`, `retry` and `orElse` are Idyll code over the
primitives; a transaction is a function whose type allows only `Stm`, so it
can be run again without anyone telling. A runtime provides:

- `stmNew(v)`: a `TVar` holding a copy of v (a `Ref`, mutable array,
  continuation or function stops the program);
- `stmBegin`: a new, empty log for this thread; `stmRead(tv)`: `some` of
  the value (the log's own write, if there is one), or `none` if tv was
  written by a commit after the transaction began (a **conflict**);
  `stmWrite(tv, v)`: v into the log;
- `stmCommit`: if nothing the log read has been written since, publish its
  writes **atomically** and answer `true`; else answer `false`;
- `stmWait`: wait until something the log read is written;
- `stmNest`, `stmMerge`, `stmRollback`: a nested log for `orElse`, kept or
  dropped (its reads kept).

**Requirement 14.14.3.1.** Committed transactions are serializable: every
run's outcome is one some order of the committed transactions, each run
alone, could give; and a transaction never computes with a view of `TVar`s
that no such order could show it.

## 14.15 Calling C, and being called

### 14.15.1 `Std.Ffi` (calling C)

`Std.Ffi` calls C through the `Process` operations `ffiOpen`, `ffiSymbol`,
`ffiAlloc`, `ffiFree`, `ffiWriteInts`, `ffiReadInts`, `ffiWriteFloats`,
`ffiReadFloats`, `ffiReadText`, `ffiFailure` and `ffiCall`, which Glade and
Silo perform (`cut_rt::ffi`). The reference interpreter calls no C: there no
library is found, `ffiAlloc` answers 0 and the reads answer nothing
[D-14.9].

- A library is opened by path or by a name the system's loader finds; a
  function is found in it by name, or taken from an address.
- A call passes up to eight integers (integers, pointers, strings) and up to
  eight floats; a string is passed as a NUL-terminated copy that lasts for the
  call. The answer is one of unit, an integer, a `double`, a `float` or a
  string (copied; a null one is ""), by the kind the program names (0 unit, 1
  integer, 2 double, 3 string, 4 float). More arguments of either kind are
  refused (an `err`).
- **Nothing checks a call.** A call that names its arguments or its answer
  wrongly is undefined behaviour of the C program, and the outcome of such a
  program is not specified.
- Memory is C's: `ffiAlloc` and `ffiFree` are `malloc` and `free`; numbers
  are read and written at an address as so many bytes each (1, 2, 4 or 8).
  The runtime never follows or frees a pointer by itself.
- Supported on Unix (x86-64 and AArch64 System V calling conventions) and on
  Windows on x86-64.

### 14.15.2 `@export` (being called by C)

A function marked `@export` (or `@export(name)`) is one C can call, by its
own name or the one given (§5). Its parameters and its result must be of a
type C can pass: `Int`, a sized integer, `Float`, `Float32`, `Bool`, `Char`
or `()`; and its effects at most those the runtime handles. A front end
refuses anything else ("C cannot call this"). The lowering writes `export
"name" = f -> ρ` for each, and a program with exports is built as a library,
not an executable (§15.7, §16.6); the entry the front end also writes is
not run.

### 14.15.3 The ABI of an export

Each export is a C function with the platform's C calling convention, its
parameters in order, with these C types:

| representation | C type | as the word |
| --- | --- | --- |
| `i64` | `int64_t` | itself |
| `i8` `i16` `i32` | `int8_t` `int16_t` `int32_t` | sign-extended |
| `u8` `u16` `u32` `u64` | `uint8_t` `uint16_t` `uint32_t` `uint64_t` | zero-extended |
| `f64` | `double` | its bits |
| `f32` | `float` | its bits, in the low half |
| `bool` | `uint8_t` (0 or 1) | zero-extended |
| `char` | `uint32_t` (the code point) | zero-extended |
| `unit` | `void` (as a result); no parameter is passed for a `()` argument | 0 |

Beside its exports, every library defines three functions for its host:

- `int32_t idyll_failed(void)`: 1 if the latest call this OS thread made into
  the library failed (a stop of §14.11.2 in it), 0 otherwise;
- `int64_t idyll_failure_message(char *buf, int64_t cap)`: why, copied to
  `buf` as NUL-terminated text, cut at a character to fit; answers the
  message's whole length in bytes, or 0 if the call did not fail;
- `void idyll_failures_quiet(int32_t quiet)`: with `quiet` nonzero, a failing
  call no longer writes its message to standard error.

A failure inside an exported call ends that call, not the process; what the
call returns then is unspecified, and the host must ask `idyll_failed`. A
library built for iOS is static (`lib<Name>.a`), elsewhere shared
(`lib<Name>.so`, `lib<Name>.dylib`, `<Name>.dll`). [D-16.4]

### 14.15.4 `Std.Low` and `@extract` (informative)

**Note.** `Std.Low` models C's memory as an effect (`Mem`) with a handler,
`runMem`, written in Idyll, so a program using it runs on every runtime like
any other. Functions marked `@extract` can in addition be compiled to C by
the Rust compiler's own pass, `idyllic --extract DIR PACKAGE`
(`compiler/idyllic-extract`, docs/LOW.md); that C has no runtime, and is
called from Idyll through `Std.Ffi`. It does not go through Cut and is not
part of what a runtime must do. Its arithmetic is required to be Idyll's
(wrapping at each width, shifts modulo the width, `MIN / −1` wrapping, a
division by zero stopping), so that its answers agree with the model's.

## 14.16 Agreement with the specification

### 14.16.1 The requirement

**Requirement 14.16.1.1 (agreement).** For every well-typed Idyll program
P, and every runtime R (Glade, with any of its engines, §15.5; Silo, at any
optimisation level, with or without a profile, §16.5), running the Cut that
P lowers to on R must have the **same observable outcome** (§14.1.3) as P has
by the specification of chapter 12.

The reduction relation of §12.4 is the specification. The reference
interpreter `idyll-eval` (a CEK machine for elaborated Core,
`idyll-eval/src/lib.rs`), with its world (`compiler/idyllic-world`), is the
machine §12.7–§12.8 show implements it, and the tests compare against it.
Agreement is checked by
`idyll-eval/tests/spec.rs` (Glade, and Glade and Silo for programs that stop
or exit), by the Cut corpus (`cut-corpus/`, run on both by
`scripts/cut-corpus.py`, and by each runtime's own `tests/corpus`), and by
`idyll-eval/tests/machines.rs` (the back end's Cut interpreter and AxCut
machine) [D-14.3].

### 14.16.2 What may differ

Two outcomes are the same when all of these agree, with these exceptions:

1. **The answer** as the REPL shows it, or there being nothing to show.
2. **What was printed** to standard output, byte for byte.
3. **How it ended**: returned; exited, with the same status (§14.11.3);
   stopped. The **wording of a stop's message** may differ between runtimes
   and from the specification; that it stopped, and what it printed before,
   may not.
4. **A program that does not end** agrees with any run that has not ended.
   (A test gives the specification a budget of steps and takes a program that
   exhausts it to diverge.)
5. **Nondeterminism.** A program that performs `Random`, `Entropy`,
   `Time.now` or `Time.monotonic` agrees on how it ended, not on what it
   printed or answered. A program with more than one thread agrees if its
   outcome is one of those some scheduling allows (§14.14.1). What the world
   answers (files, the environment, the process id, `Process.currentExe`,
   standard input) is input: two runs agree if, given the same answers, they
   give the same outcome.
6. **Resources.** A run that exhausts memory or a stack, or is killed, is
   not compared.
7. **What standard error says** other than the program's own writes (a
   runtime's account of a build, a profile, a log line's time stamp).

## 14.17 Evaluation

**This section is informative.** The normative dynamic semantics is chapter
12 ([12-dynamic.md](12-dynamic.md)), a small-step operational
semantics on Core (decided by Chris on 2026-12-29). Chapter 12 defines the
meaning of Core; the meaning of Cut is then fixed by §14.16.1 and §12.8.3:
a runtime's run of P's Cut must agree with chapter 12's meaning of P's
Core, and the lowering of §14.8 must preserve it. Rules `R-Cut-*` for
Cut's own steps are not written; the description below is how Cut runs.

**Informally**, Cut runs by cut elimination, as the back end's reference
interpreter (`cut::interp` in Glade's repository) does:

- `<K(v⃗) | case {.. K(x⃗) => s ..}>` runs `s` with x⃗ bound to v⃗ (a `_`
  arm if no arm matches; with neither, the program stops);
- `<μ k. s | c>` runs `s` with k standing for c;
- `<v | μ̃ x. s>` runs `s` with x bound to v; `let x = v in s` likewise;
- `<cocase {.. m(x⃗; k⃗) => s ..} | m(v⃗; c⃗)>` runs `s` with x⃗ and k⃗
  bound;
- `f(v⃗; c⃗)` runs f's body with its parameters bound;
- `prim op(v⃗; c⃗)` gives what §14.9 says to the continuation (to the false
  or true one, for a test);
- `<v | halt>` ends a val (the value is the val) or the entry (§14.11.1);
- `handle` and `perform` as §14.7.2 says; a `perform` no handle answers is
  the runtime operation the `native` table binds (§14.12);
- `error "m"` stops with m.

Every argument of a call, a primitive or a constructor is a value by the time
it is used (the lowering computes each into a variable first, §14.8.4), so
there is no question of order inside a statement.

## 14.18 Versions

The first line of a program is `cut` and a version. This chapter specifies
**version 0**. A reader must refuse a version it does not know, saying which
it found, rather than guess. Adding a primitive or a runtime operation does
not change the version (an older reader refuses the unknown name, C-Read-Prim).
Changing a statement, a representation, or what a table means does. A
runtime of version 0 must accept every well-formed program of version 0.

**Note.** Idyll and its runtimes are released separately: an Idyll release
names the runtimes it needs (`release/requires`: a channel and a day, such as
`glade nightly 2026-12-21`), and idyllup installs them beside it. A Cut text
written by a newer Idyll may use a primitive or an operation an older runtime
does not know, which it refuses by C-Read-Prim (the driver then suggests updating
the runtime).

## 14.19 Sources

- Glade's repository (`/home/claude/idyll-org/glade`): `docs/CUT.md`;
  `crates/cut/src/parse.rs` (the reader: tokens, grammar, C-Read-Version,
  C-Read-Source, C-Read-Applied, C-Read-Row), `crates/cut/src/lib.rs` (`Rep::named`,
  `VERSION`), `crates/cut/src/any.rs` (§14.6.4), `crates/cut/src/interp.rs`
  (the Cut reference interpreter), `crates/cut/src/lower.rs` (`prim_named`);
  `crates/cut-rt/src/lib.rs` (`Prim`, names and arities), `num.rs`, `text.rs`,
  `hash.rs`, `thread.rs`, `stm.rs`, `ffi.rs`, `roles.rs`;
  `crates/glade/src/prims.rs`, `native.rs`, `vm.rs`.
- Silo's repository (`/home/claude/idyll-org/silo`): `crates/silo-llvm/src/emit.rs`
  (`divide`, inline shifts, `c_type`, `HOST_API`), `crates/silo/src/lib.rs`,
  `native.rs`, `prims.rs`, `docs/SILO.md`.
- Idyll: `compiler/idyllic-cut/src/lib.rs`, `parse.rs`, `print.rs`,
  `check.rs` (`certain`, `goes`, `alike`, `same_kind`), `copies.rs`, `flow.rs`,
  `run.rs`, `lower.rs` (`NATIVE`, `ROLES`, `lower_with`, `prim`, `native`),
  `lower/natives.rs`; `compiler/idyllic-builtins/src/lib.rs` (`Native`,
  `Prim`), `num.rs`, `strings.rs`, `hash.rs`; `compiler/idyllic-world/src/lib.rs`;
  `compiler/idyllic/src/runtime.rs`; `idyll-eval/src/lib.rs`,
  `idyll-eval/tests/spec.rs`, `machines.rs`; `cut-corpus/README.md`;
  `IdyllBoot/src/Cut.idl`, `CutRead.idl`, `Certain.idl`; `lib/Std/src/Ffi.idl`,
  `Fs.idl`, `Thread.idl`; `TUTORIAL.md` (How programs run, Erasure,
  Compiling to native code, Calling C, Threads); `docs/LOW.md`.
- Audit notes (read, then checked against the code and by running):
  `audit/std-unsafe.md` (STD-11, STD-12), `audit/ci-release.md`.
