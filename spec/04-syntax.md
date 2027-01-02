# 4. The grammar of programs

**Status: draft.** This chapter gives the context-free grammar of an Idyll
module: what sequences of tokens are programs, and the tree each one is
read as. What the names in that tree mean is chapter 5; what the forms
mean is chapters 7–11, by way of the Core each elaborates to.

## 4.1 Input, notation and conventions

### 4.1.1 What the grammar reads

The grammar reads the token stream of one module (one file, §5.2) after
four steps, in this order:

1. **Lexing** (§2): the characters become tokens.
2. **Layout** (§3): the virtual tokens `⟨{⟩`, `⟨;⟩` and `⟨}⟩` are
   inserted, and every `NEWLINE` token is dropped. The whole file is
   wrapped in one virtual block, `⟨{⟩ … ⟨}⟩`.
3. **Macro expansion** (§13): every `macro m where` declaration
   (§4.4.11) is taken out of the stream, and every macro call (§4.5.14) is
   replaced by the tokens it expands to. The grammar below therefore never
   sees a macro declaration or a macro call; both are given here only as
   token-level shapes, so that a reader knows what text they occupy.
4. **Negative literals** (§4.1.5): a `-` written directly before a number
   becomes part of that number.

Fixity declarations (§4.9) are read off the token stream before the
grammar is applied to it, so that every operator chain can be grouped as
it is parsed.

### 4.1.2 Notation

The grammar is written in the EBNF of §1.4 and the README: `::=`, `|`,
`x?`, `x*`, `x+`, `( … )`, terminals in `'quotes'`, token classes in
`UPPER_CASE`, nonterminals in `lower_case`. In addition:

- A quoted terminal whose spelling is a **reserved word** or a punctuation
  token of §2 (`'let'`, `'('`, `'->'`) denotes that token.
- A terminal written in **double quotes** (`"record"`, `"pub"`) denotes a
  `LOWER_IDENT` token with exactly that text: a **soft keyword**, which is
  a keyword only at the place the grammar names it (§4.1.4).
- A quoted operator spelling that is not a token of its own (`'..'`,
  `'::'`, `'.*'`, `'...'`, `':?'`, `'|>'`) denotes the `OP` or `CON_OP`
  token with exactly that text.
- `SEMI ::= ';' | '⟨;⟩'`.
- Three block forms are used throughout. In each, `X` is the item:

  ```
  block(X)   ::= '⟨{⟩' items(X) '⟨}⟩' | '{' items(X) '}'
  items(X)   ::= SEMI* ( X ( SEMI X )* SEMI? )?
  block1(X)  ::= '⟨{⟩' items1(X) '⟨}⟩' | '{' items1(X) '}'
  items1(X)  ::= X ( SEMI X )* SEMI?
  ```

  `block` admits leading separators (what a leading comment or blank line
  leaves) and may be empty; `block1` has at least one item and no leading
  separator.
- `commas(X) ::= X ( ',' X )*`.

**Alternatives are ordered.** Where two alternatives of one rule can both
match a prefix of the input, they are tried in the order written and the
first that succeeds is taken; an alternative that fails gives way to the
next from the point where the rule started, however far it got (the
grammar is a parsing-expression grammar over tokens with full
backtracking). A repetition `x*` takes as many `x` as it can and keeps
them. The ambiguities this settles, and the few places where a parse
*commits* and does not backtrack, are listed in §4.10.

### 4.1.3 Token classes

The token classes below are §2's; the right-hand column names the token of
the Rust lexer (`compiler/idyllic-lexer/src/token.rs`) for reference.

| Class | Is | Rust token |
| --- | --- | --- |
| `UPPER_IDENT` | `Nat`, `Just'` | `UpperIdent` |
| `LOWER_IDENT` | `x`, `_go`, `x'` (and every soft keyword) | `LowerIdent` |
| `QUAL_UPPER` | `Nat.Z`, `App.Syntax.Expr`: two or more upper-case segments, no spaces | `QualUpper` |
| `QUAL_LOWER` | `M.double`, `Std.Num.Int.max`: upper-case segments then one lower-case | `QualLower` |
| `OP` | a run of `!$%&*+./<=>?@\|\~:^-` not starting with `:` and not a punctuation token | `OpIdent` |
| `CON_OP` | the same starting with `:`, `::`, `:?` | `ConOpIdent` |
| `BACKTICK` | `` `plus` ``, `` `M.f` ``, its text without the backticks | `BacktickIdent` |
| `GOAL` | `?name`, its text without the `?` | `Goal` |
| `INT`, `FLOAT`, `STRING`, `CHAR` | literals | `Int`, `Float`, `Str`, `Char` |
| `INTERP_START`, `INTERP_MID`, `INTERP_END` | the pieces of `"a ${x} b"` | `InterpStart` … |

The punctuation tokens are `(` `)` `{` `}` `[` `]` `!` `#` `\` `:` `;` `,`
`.` `=` `<-` `->` `=>` `|` `_` `@`, and `∞` (also spelled `inf`). The
reserved words are `module`, `mod`, `use`, `data`, `codata`, `effect`,
`Type`, `where`, `let`, `in`, `case`, `cocase`, `of`, `handle`, `with`,
`if`, `then`, `else`, `and`, `or`, `inf`.

`<-` and `mod` are tokens that no rule of this grammar uses: a program
containing either outside a comment or a string is refused with a parse
error.

### 4.1.4 Soft keywords

These words are `LOWER_IDENT` tokens, and so ordinary names, except at the
one place the grammar names them:

| Word | A keyword | Section |
| --- | --- | --- |
| `record`, `trait`, `instance` | first in an item | §4.4.6–4.4.8 |
| `macro` | first in an item (seen by macro expansion, §13) | §4.4.11 |
| `infixl`, `infixr`, `infix` | first in an item, before an `INT` | §4.9.2 |
| `as` | after a `use`'s path | §4.4.13 |
| `auto` | first inside `{ … }` of a binder | §4.7.2 |
| `return` | first in a handler's clause | §4.5.11 |
| `impossible` | where a right-hand side would start | §4.4.2 |

Attribute names (`pub`, `pkg`, `super`, `cfg`, `seq`, `nil`, `cons`,
`many`, …) are `LOWER_IDENT` too, and keywords only after `@` (§4.3).
`otherwise` is no keyword: it is a value the prelude gives (§5.4).

`of` and `handle` are reserved, but the layout pass (§3) turns them back
into `LOWER_IDENT` wherever they do no keyword's work. The grammar here
sees whichever token layout left.

### 4.1.5 Negative literals

Before the grammar is applied, each `INT` or `FLOAT` token *t* is merged
with an `OP` token `-` immediately before it into one literal token,
negated, when:

1. the `-` ends exactly where *t* starts (no space between), and
2. the token before the `-` (ignoring virtual tokens) does **not** end
   exactly where the `-` starts while being an *operand end*: an
   `UPPER_IDENT`, `QUAL_UPPER`, `QUAL_LOWER`, `LOWER_IDENT`, `GOAL`, a
   literal, `INTERP_END`, `)`, `}`, `]`, `_`, `∞` or `Type`.

So `-1`, `f -1` (`f (-1)`), `(-1)`, `#[1, -2]`, `x - -1` and a pattern
`-1` are negative literals, and `x - 1`, `x-1`, `f x-1` and the section
`(- 1)` are subtraction. The number is negated as written:
`-9223372036854775808` is an `Int`, and `-0.0` is negative zero. An `INT`
whose value does not fit in 64 bits (after negation) is a parse error.

## 4.2 Modules

```
module      ::= '⟨{⟩' items(item) '⟨}⟩'
item        ::= attribute* item_body
item_body   ::= module_block
              | fixity_decl
              | data_decl
              | record_decl
              | trait_decl
              | instance_decl
              | effect_decl
              | use_decl
              | decl
              | expr
```

The alternatives of `item_body` are tried in the order written.

A module is a sequence of items (an empty file is an empty module). The
items are **declarations**, except that the **last** item of the
package's **root module** (§5.2.3) may be an expression, `expr`: the
module's *body*, what running the program computes when it has no `main`.
The last item of any other module file must not be an expression
**[D-4.6]**.

The following are refused with a parse error:

- an `expr` item that is not the last item (`an expression can only come
  last in a program`), unless it reads as an upper-case signature (§4.4.1);
- an `expr` item inside a `module_block` (§4.4.12) that does not read as
  an upper-case signature (`a module inside a file has no expression of
  its own`);
- an attribute other than `@linear` and `@allow` on an `expr` item
  (`an expression has no attributes`).

**Note.** A root module whose only item is `let … in e` is taken as
those declarations at the top level and that body (§5.3.1).

## 4.3 Attributes

```
attribute   ::= ( vis_attr | cfg_attr | seq_attr | '@' "native"
                | '@' "terminating" | '@' "test" | export_attr
                | '@' "hint" | '@' "match_pattern" | '@' "linear"
                | derive_attr | derive_macro_attr | other_attr ) SEMI?
vis_attr    ::= '@' "pub" ( '(' ( "pkg" | "super" ) ')' )?
cfg_attr    ::= '@' "cfg" '(' commas(cond) ')'
cond        ::= cfg_name ( '=' STRING | '(' commas(cond)? ')' )?
cfg_name    ::= LOWER_IDENT | UPPER_IDENT
seq_attr    ::= '@' "seq" '(' "nil" '=' ctor_name ',' "cons" '=' ctor_name ')'
export_attr ::= '@' ( "export" | "extract" ) ( '(' LOWER_IDENT ')' )?
derive_attr ::= '@' "derive" '(' commas(UPPER_IDENT | QUAL_UPPER) ')'
derive_macro_attr ::= '@' "derive_macro" '(' UPPER_IDENT ')'
other_attr  ::= '@' LOWER_IDENT ( '(' commas(literal)? ')' )?     -- any name but "cfg"
```

An attribute may stand on a line of its own (the optional `SEMI` is the
`⟨;⟩` layout inserts after it) or before its item on the same line. The
alternatives are tried in the order written, so `other_attr` takes only
names none of the others take; a malformed `@cfg(…)` is reported as a
`@cfg`, never read as `other_attr`.

Every attribute the parser accepts, where it may stand, and where its
meaning is given:

| Attribute | Arguments | On | Meaning |
| --- | --- | --- | --- |
| `@pub`, `@pub(pkg)`, `@pub(super)` | none, or one of the words `pkg`, `super` | a data type, record, trait, effect, signature, equation, instance, `use` | visibility, §5.9; on a `use` only `@pub` (`a use is given on with @pub, or not at all`) |
| `@cfg(c)` | one condition, §13 | any item but an expression or a fixity declaration; a constructor, a record field, an effect operation (§4.4.3–4.4.9); a local definition's signature or first equation (§4.5.6) | conditional compilation, §13 |
| `@seq(nil = N, cons = C)` | two constructor names, in this order | a `data` declaration | what `#[…]` builds the type with, §11 |
| `@native` | none | a signature (lower- or upper-case) | a primitive declared with its type, §6; refused outside the package `Std` by the checker |
| `@terminating` | none | a signature, an instance; a local definition's signature (§4.5.6) | the definition is taken to end, §7 |
| `@test` | none | a signature | a test, run by `idyll test` |
| `@export`, `@export(name)` | optionally a `LOWER_IDENT` | a signature | a function C may call, by its own name or `name` |
| `@extract`, `@extract(name)` | optionally a `LOWER_IDENT` | a signature | a `Std.Low` function written out as C |
| `@hint` | none | a signature | offered to the search for auto arguments, §11 |
| `@match_pattern` | none | a signature | a pattern may name the definition, §4.6, §11 |
| `@linear` | none | any item | every unannotated explicit binder of the **whole module** is `[1]`, §8 **[D-4.1]** |
| `@derive(T, …)` | one or more upper-case names, maybe qualified | a `data` or `record` declaration (not a trait) | instances written for it, §13 |
| `@derive_macro(D)` | one `UPPER_IDENT`, not `Display`, `Debug`, `PartialEq`, `PartialOrd` | a signature | the function is the derive `D`, §13 |
| `@allow("rule", …)` | one or more `STRING`s | any item; a local definition (§4.5.6) | read by `idyll lint` only; no meaning to the language |
| `@many` | none | an effect operation only (§4.4.9) | the operation may be resumed more than once, §9 |
| `@name(lit, …)` (any other) | zero or more literals | a `data` or `record` with a derive that is not a built-in one, and its constructors | kept for that derive to read, §13 |

Each of `@pub…`, `@seq`, `@native`, `@terminating`, `@test`, `@hint`,
`@match_pattern`, `@derive`, `@derive_macro` may be given at most once on
an item, and `@export` and `@extract` together at most once
(`this attribute is given twice`). `@cfg`, `@linear`, `@allow` and other
attributes may repeat.

An attribute on an item it does not go on is a parse error, with a
message naming where it goes (`@native goes on a signature, f : a`,
`@terminating goes on a definition's signature, f : a`, `@derive goes on a
data type`, `@seq goes on a data type`, `@cfg goes on a declaration, not a
fixity`, …). A `module_block` takes no attribute but `@cfg` and `@allow`
(`a module takes no attribute: what is in it does`). An `other_attr` anywhere but on a data
type or record with a non-built-in derive, or its constructors, is an
error: `@x is not an attribute Idyll knows`.

**Note.** An upper-case signature, `Matrix : Type`, is read as an
annotated expression (§4.4.1); when such an item carries an attribute that
only goes on a signature, it is read as the signature.

**Local definitions.** A declaration in a `let` block or a `where` clause
(`let_line`, §4.5.6) may carry attributes too, written as on an item, each
on a line of its own or before the declaration on its line. Three have a
meaning there, the one they have at the top level: `@terminating` on a
local signature (the definition is taken to end, §7.10.7; on any other
local declaration, `@terminating goes on a definition's signature, f :
a`), `@cfg` on a local signature or first equation (the definition, with
the equations of its name after it that carry no `@cfg` of their own, is
left out where the condition does not hold, as at the top level, §13), and
`@allow`. Any other attribute the parser reads is refused there with a
parse error, `@pub goes on a top-level declaration: a local definition is
seen only where it is bound` (with the attribute's own name), and an
`other_attr` with `@x is not an attribute Idyll knows`. An attribute in
front of a pattern binding is refused, `an attribute goes on a
declaration; (a, b) = e binds a pattern`. `@terminating` may be given at
most once on a local declaration. IdyllBoot reads them as the Rust
compiler does (D-4.7, closed).

## 4.4 Declarations

```
decl        ::= wild_def | copattern_def | prefix_def | infix_def | signature
def_name    ::= LOWER_IDENT | '(' OP ')' | UPPER_IDENT
sig_name    ::= LOWER_IDENT | '(' OP ')'
```

`decl` is also what a `let` block, a `where` clause, a trait and an
instance contain (§4.5.6, §4.4.2, §4.4.7–4.4.8). Its alternatives are
tried in the order written.

### 4.4.1 Signatures

```
signature   ::= sig_name ':' comp_type
```

`f : A` declares the type of `f`. `comp_type` (§4.7.1) may carry an
effect row: `main : () -> () ! Eff`.

An **upper-case signature**, `Matrix : Nat -> Nat -> Type`, is not a
`signature`: it parses as an `expr` item, an annotation
`UPPER_IDENT ':' expr` (§4.5.2), and the module reads an item of exactly
that shape, a single unqualified `UPPER_IDENT` annotated, as the signature
of that name whenever it is not the last item of the root module (or
whenever it carries an attribute that goes on a signature). Its type is
therefore an `expr`, not a `comp_type`: an upper-case signature cannot be
written with an effect row.

**Note.** As the last item of a root module, `Matrix : T` is the body,
an annotated expression.

### 4.4.2 Equations

```
prefix_def  ::= def_name param* ( ':' comp_type )? rhs
              | def_name param+ "impossible"
infix_def   ::= operand op_name operand rhs
op_name     ::= OP | BACKTICK                     -- a BACKTICK with no '.' in it
wild_def    ::= '_' ( ':' comp_type )? '=' expr
param       ::= '(' binder_name+ annotation ')'   -- each name one parameter
              | apat
binder_name ::= LOWER_IDENT | '_'

rhs         ::= plain_rhs | with_rhs₁
plain_rhs   ::= ( '=' expr | guard+ ) where_clause?
guard       ::= '|' expr '=' expr
where_clause ::= 'where' block1(let_line)
```

A **defining equation** `f p₁ … pₙ = e` gives `f` by matching its
arguments against the patterns `pᵢ` (§4.6). An equation with no parameters
defines a value. The equations of one name that follow each other form one
definition when they all have patterns (§5.10.2).

- **Result type.** `f p₁ … pₙ : B = e` annotates the right-hand side with
  `B`. With no parameters, `x : A = e` is instead the signature `x : A`
  written inline, when it is the definition's only equation and it has no
  separate signature (§5.10.2).
- **Grouped parameters.** `(x y : [2] A)` is two parameters, `(x : [2] A)`
  and `(y : [2] A)`, each with the annotation.
- **Operators.** `(<+>) : …` declares an operator; it is defined either
  prefix, `(<+>) a b = …`, or **infix**, `a <+> b = …`, `` a `plus` b = …``:
  `infix_def` defines `op_name` by the equation `op_name operand₁
  operand₂`. An operator beginning with `:` (`CON_OP`) is a constructor
  and cannot be defined by an equation.
- **Upper-case definitions.** `def_name` may be an `UPPER_IDENT`: a
  definition of a type-level function, `Matrix r c = Vec r (Vec c Int)`.
- **`impossible`.** `f p₁ … pₙ impossible` (n ≥ 1, no result type) says
  that no value can match the patterns (§7). It parses as an equation whose
  last parameter is the name `impossible` and which has no right-hand
  side; the parser removes that parameter. Anywhere else `impossible` is a
  name.
- **Wildcard definition.** `_ = e` (optionally `_ : A = e`) runs `e` for
  its effects and binds its value to nothing. Each `_` binds a distinct,
  unwritable name, so a `let` block may hold several.
- **Guards.** `f x | g₁ = e₁ | g₂ = e₂` takes the first `eᵢ` whose guard
  holds; if none holds, the next equation is tried (§11).
- **`where`.** A `where_clause` after a right-hand side holds
  declarations and pattern bindings (`let_line`, §4.5.6) in scope in that
  right-hand side: in a plain one, around its expression; in a guarded
  one, around each guard and each guarded expression. When the last guard
  is `True` or the prelude's `otherwise` (one the clause does not itself
  bind), the guards are read as an `if` chain with the `where` around the
  whole chain, once (§11). A `where` belongs to one equation, not to the
  definition.

Every equation's right-hand side is committed to once its `=`, `|` or
`with` is read: an error after it is reported there rather than causing
the equation to be re-read as another alternative of `decl` (§4.10).

### 4.4.3 Copattern equations

```
copattern_def ::= copattern_lhs plain_rhs
copattern_lhs ::= ( '(' ( copattern_lhs | def_name' param* ) ')' | def_name' )
                  '.' dtor_path param*
def_name'   ::= LOWER_IDENT | '(' OP ')'
dtor_path   ::= UPPER_IDENT | QUAL_UPPER        -- `D`, or `D.E` for two in a row
```

`(f p).D q = e` defines what the destructor `D` of a codata type observes
of `f p`, given `q` (§7, §11, docs/CODATA.md). Projections nest:
`((f p).D q).E r = e`, and `(f p).D.E = e` (the lexer makes `D.E` one
`QUAL_UPPER`, which is split into its segments). A definition with no
arguments needs no parentheses: `ones.Head = 1`. The patterns of the
equation are `f`'s parameters, then a *projection pattern* `.D`, then
`D`'s arguments, and so on (§4.6). A copattern equation has a plain
right-hand side (no `with`).

### 4.4.4 Views: `with`

```
with_rhsₖ    ::= 'with' expr block1(with_clauseₖ)          -- for k ≤ 4
              | plain_rhs
with_rhs₅    ::= plain_rhs
with_clauseₖ ::= '...' '|' pattern clause_rhsₖ
              | def_name' param* ( '|' pattern )ᵏ clause_rhsₖ
clause_rhsₖ  ::= with_rhsₖ₊₁ | "impossible"
```

`f p₁ … pₙ with e` matches what `e` is, in a block of equations under it
(docs/VIEWS.md). Each equation under a `with` at depth *k* either repeats
the defined name and its own patterns and then gives *k* patterns after
bars, one for each enclosing `with` (the last for this one), or writes
`...` for "the patterns of the equation above, again" and one pattern for
this `with`. Each may itself end in `with`, to a depth of **4**; past
that, a right-hand side is plain. An equation under a `with` must define
the same name as the one above it (`an equation under a with defines what
the one above it does, f, or says ...`).

### 4.4.5 Data and codata types

```
data_decl   ::= ( 'data' | 'codata' ) UPPER_IDENT tparam* ( ':' expr )? data_body?
tparam      ::= LOWER_IDENT | '(' LOWER_IDENT ':' expr ')'
data_body   ::= '=' ctor ( '|' ctor )*
              | 'where' block(ctor_sig)
ctor        ::= ctor_attrs ctor_name field*
ctor_sig    ::= ctor_attrs ctor_name ':' expr
ctor_name   ::= UPPER_IDENT | '(' ( UPPER_IDENT | CON_OP ) ')'
ctor_attrs  ::= ( ( cfg_attr | other_attr ) SEMI? )*
field       ::= UPPER_IDENT | LOWER_IDENT | QUAL_UPPER | QUAL_LOWER | 'Type' | '(' ')'
              | '(' commas(expr) ')'
```

- `data T a = C a | D` gives constructors by their fields. A field is one
  of the atoms listed: a compound type is parenthesised, `Cons a (List a)`;
  a tuple type `(A, B)` and a qualified name are atoms.
- `data T : K where C : A` gives each constructor its whole type, so that
  it may choose the type's indices. `K`, after the parameters, is the kind
  of the indices.
- A declaration with neither body, `data Void`, has no constructors; so
  does `data T where` with an empty block.
- `codata T a where D : T a -> B` declares a codata type by its
  destructors, each with its whole type, whose first explicit argument is
  the value observed. When that argument's binder carries no grade it is
  given `[0..1]` (§8). A `codata` declaration with `=` is a parse error
  (`a codata type is declared by its destructors' types`).
- A constructor or destructor whose `@cfg` does not hold is not one (§13).

### 4.4.6 Records

```
record_decl ::= "record" UPPER_IDENT tparam* '=' '{' ( commas(rfield) ','? )? '}'
rfield      ::= ( cfg_attr SEMI? )* LOWER_IDENT ':' expr
```

`record P a = { x : A, y : B }` declares a data type `P` with one
constructor, also called `P`, whose fields have names; each field's type
may mention the fields before it. The braces are explicit (they are not a
layout block). With it come the fields' projections, named `P.x`
(§5.5.6, §11).

### 4.4.7 Traits

```
trait_decl  ::= "trait" expr 'where' block(trait_entry)
trait_entry ::= UPPER_IDENT ':' expr          -- an associated type
              | decl                           -- a method's signature, or a default's equation
```

The head, an `expr`, must have the shape
`S₁ => … => Sₘ => C p₁ … pₙ`, where `C` is an unqualified `UPPER_IDENT`
and each `pᵢ` is a `LOWER_IDENT` or `(LOWER_IDENT : expr)`; the `Sⱼ` are
superclasses (§4.7.2 for `=>`, and a tuple of them, `(S₁, S₂) =>`).
Anything else is a parse error (`a trait is declared as trait Name params
where, its superclasses first`). The entries are method signatures,
associated types (an upper-case name whose type is a universe or a
function to one), and equations giving default methods. A default for a
name the trait does not declare is an error, and so is `@native` on an
entry.

### 4.4.8 Instances

```
instance_decl ::= "instance" ( LOWER_IDENT ':' )? expr 'where' block(decl)
```

`instance Describe Int where …` gives a trait's methods for a type, by
equations; `instance Describe a => Describe (List a) where …` with what it
needs first; `instance loud : Describe Int where …` with a name, which
makes it an instance used only where given by hand (§11). The head must be
a trait name applied to arguments, after any `=>` prefixes (`an instance
is of a trait applied to its arguments`). Entries are equations only (`an
instance's methods are given by equations; their types are the trait's`);
the equations of one method must all have the same number of parameters.

### 4.4.9 Effects and effect aliases

```
effect_decl ::= 'effect' UPPER_IDENT tparam* 'where' block(op_sig)
              | 'effect' UPPER_IDENT tparam* '=' row
op_sig      ::= ( cfg_attr SEMI? )* ( '@' "many" )? LOWER_IDENT ':' expr
```

`effect State (s : Type) where get : () -> s; put : s -> ()` declares an
effect and its operations (§9). `@many` marks an operation a handler may
resume more than once.

`effect St s = {State s, Div}` names a row: it is the definition
`St = \(s : [] Type) -> {State s, Div}` (each parameter at grade `[]`, of
kind `Type` unless it says another), a term of type `Effect` (§9).

### 4.4.10 Native declarations

```
native_decl ::= '@' "native" ( signature | UPPER_IDENT ':' expr )
```

`@native f : A` declares a primitive every back end implements, with its
type, and no equation. It is an attribute on a signature (§4.3), and only
the top level of a module may hold one. Only the package `Std` may declare
natives (refused by the checker, §7).

### 4.4.11 Macro declarations (token level)

```
macro_decl  ::= "macro" LOWER_IDENT 'where' '⟨{⟩' macro_rules '⟨}⟩'
```

A macro declared by its rules (§13). It is recognised on the laid-out
tokens where an item starts, and removed before parsing, with the
separator after it. Its block must be a **layout** block: `macro m where
{ … }` with explicit braces is an error (`macro m is written macro m where
and its rules, one to a line`). A `@cfg` on it is an error. The rules'
grammar is §13's.

### 4.4.12 Modules inside a file

```
module_block ::= 'module' UPPER_IDENT 'where' block(item)
```

`module M where` and a block of items is the module `M` under the one it is
written in (§5.3.2). It takes no attribute but `@cfg` and `@allow`, and has no
body expression (§4.2).

### 4.4.13 `use`

```
use_decl    ::= 'use' use_path '.*'? ( "as" UPPER_IDENT )? ( '(' commas(use_name) ')' )?
use_path    ::= UPPER_IDENT | QUAL_UPPER
use_name    ::= LOWER_IDENT | UPPER_IDENT | '(' ( OP | CON_OP ) ')'
```

The meaning of each form is §5.6. Syntactic restrictions: a path is
upper-case throughout (so `use M.f`, whose last segment is lower-case and
lexes as a `QUAL_LOWER`, is a parse error: write `use M (f)`); `.*` takes
neither an alias nor a list (`use M.* brings everything in M; it takes no
names and no alias`). A macro or derive is named in a list by its own name,
without `!` (§5.6).

## 4.5 Expressions

```
expr        ::= lambda | let_box | let_expr | case_expr | cocase_expr
              | if_expr | handle_expr | arrow
```

The precedence levels, loosest first:

| Level | Rule | Forms |
| --- | --- | --- |
| 1 | `expr` | `\`, `let`, `case`, `cocase`, `if`, `handle`, arrows |
| 2 | `arrow` | `(x : A) -> B`, `A -> B`, `C a => B` |
| 3 | `annot` | `e : A` |
| 4 | `range` | `lo .. hi` |
| 5 | `chain` | operators, by fixity (§4.9) |
| 6 | `app` | application, `f {A}`, `f @{d}` |
| 7 | `proj` | `e.x`, `e.D` |
| 8 | `atom` | names, literals, brackets |

A form of level 1 extends as far to the right as it can, and is not an
operand: `1 + if c then a else b` and `f \x -> x` are parse errors; write
`1 + (if c then a else b)`, `f (\x -> x)`.

### 4.5.1 Arrows and telescopes

```
arrow       ::= telescope | annot ( ( '->' | '=>' ) comp_type )?
telescope   ::= domain+ '->' comp_type
domain      ::= '(' LOWER_IDENT+ annotation ')'
              | '{' "auto" LOWER_IDENT+ annotation '}'
              | '{' LOWER_IDENT+ annotation '}'
annotation  ::= ':' ( grades expr | expr )
grades      ::= '[' ']' | '[' expr ']' | '(' expr ',' expr ')'
```

- A **telescope**, `{a : Type} (x y : a) -> B`, is a dependent function
  type, one binder per name: explicit in parentheses, implicit in braces,
  `auto` in braces after the word `auto` (§7, §11). It is tried first;
  `(f x) -> B` is not a telescope (its parenthesis does not hold names and
  a colon), and falls through to the arrow.
- **Grades.** `(x : [r] A)` gives the binder's grade `r`; `(x : (s, r) A)`
  gives both its use grade `s` and the grade `r` at which the rest of the
  type mentions it (§8). `[]` alone is `[0..∞]`. When the parenthesis
  after the colon is not a pair of grades followed by a type, the
  annotation is read with no grades, so `(f : (a, b) -> c)` is a binder of
  a function type whose argument is a tuple.
- `A -> B` is a non-dependent function type, **right associative**:
  `A -> B -> C` is `A -> (B -> C)`. Its domain is an `annot`.
- `C a => B` is `{auto _ : C a} -> B`: an unnamed auto binder. A tuple of
  constraints, `(C a, D b) => B`, is `C a => D b => B`. (An auto argument
  that is itself a tuple is written `{auto p : (A, B)}`.)
- A domain binds only `LOWER_IDENT`s: `(_ : A) -> B` is **not** a
  telescope **[D-4.2]**.

### 4.5.2 Annotations and ranges

```
annot       ::= range ( ':' expr )?
range       ::= chain ( '..' chain )?
```

`e : A` annotates `e` with the type `A`. The type is an `expr`, not a
`comp_type`: an annotation carries no effect row (`(e : Int ! Div)` is a
parse error) **[D-4.5]**.

`lo .. hi` is an interval of grades (§8). `..` is not an operator of
§4.9: it neither chains nor takes a fixity.

### 4.5.3 Operator chains and sections

```
chain       ::= app ( chain_op app )*
chain_op    ::= OP                    -- any but '..'
              | CON_OP                -- any but ':?'
              | BACKTICK | 'and' | 'or'
```

A chain `e₀ op₁ e₁ … opₙ eₙ` is grouped by the fixities of its operators
as §4.9 says, and each binary node `l op r` is:

- `op l r`, the operator applied (as a name, `Var op`), for every `op` but
  `and` and `or`; a `BACKTICK` `` `f` `` is the name `f`, which may be
  qualified (`` `M.f` ``);
- `if l then r else False` for `and`, and `if l then True else r` for
  `or`: they evaluate `r` only if they have to, and are not names a
  program can define.

**Sections** are atoms (§4.5.13): `(op e)` and `(e op)` for any `chain_op`.

### 4.5.4 Application

```
app         ::= proj argument*
argument    ::= proj                       -- explicit
              | '{' expr '}'               -- implicit, given by hand
              | brace_row                  -- a row as an explicit argument
              | '@' '{' expr '}'           -- auto, given by hand
```

Application is left associative and binds tighter than any operator.
`f {A}` gives `f`'s next implicit argument by hand; `f @{d}` gives its next
auto argument (§11). A braced row of none or several effects, or with a
tail, `Box {Fs, Console}`, `Box {}`, is an explicit argument (it cannot be
an implicit one); `Box {Fs}` parses as an implicit argument, which the
checker reads as a row where an effect is expected (§9, §11).

### 4.5.5 Lambdas

```
lambda      ::= '\' lambda_binder+ '->' expr
lambda_binder ::= binder_name
              | '[' LOWER_IDENT ']'                     -- open a box
              | '(' ')'                                 -- a parameter of type ()
              | '(' binder_name+ annotation? ')'
              | '{' LOWER_IDENT '}' | '@' '{' LOWER_IDENT '}'
              | bound_pattern
bound_pattern ::= apat         -- one that starts with '(' , or `UPPER '{'` (a record pattern)
```

`\x y -> e` is `\x -> \y -> e`. `\_ -> e` binds nothing nameable; `\[x] ->
e` takes a box and binds its content (§8); `\() -> e` takes `()`;
`\(x y : [1] A) -> e` annotates each. `\{a} x -> e` and `\@{d} x -> e`
name the next implicit or auto argument: a lambda with either is read as a
one-equation function by matching (§11). A `bound_pattern`, `\(a, b) -> e`
or `\P { x } -> e`, is matched by a `case` on the parameter:
`\p -> case p of (a, b) -> e`. A pattern that can fail to match is the
checker's to refuse (§7).

### 4.5.6 `let`

```
let_expr    ::= 'let' ( block1(let_line) | items1(let_line) ) 'in' expr
let_line    ::= attribute* ( bound_pattern ( ':' expr )? '=' expr
                           | decl )
let_box     ::= 'let' ( '{' box_bind '}' | '⟨{⟩' box_bind '⟨}⟩' | box_bind ) 'in' expr
box_bind    ::= '[' LOWER_IDENT ']' '=' expr SEMI?
```

`let` holds declarations (`decl`, §4.4) and pattern bindings, local to its
body. Lines are separated by `SEMI`s or laid out (§3), or in explicit
braces. The `let_box` form is tried before `let_expr`.

- The declarations of a run of lines with no pattern binding are **one
  recursive group** (§5.10).
- A pattern binding `(a, b) = e`, or with the type of `e`, `(a, b) : (A,
  B) = e`, is `case e of (a, b) -> …` around the lines after it: it
  **splits** the block, so the lines before it do not see what it binds,
  and the lines after it do.
- `let [x] = e in b` opens a box: `x` gets the box's grade (§8). It binds
  that one name and nothing else.
- `let _ = e in b` (a `wild_def`) runs `e`, then `b`.
- A declaration may carry `@terminating`, `@cfg` or `@allow`, with the
  meaning each has at the top level (§4.3, *Local definitions*). A
  definition `@cfg` leaves out is not in the block at all: it neither
  binds its name nor splits the block.

### 4.5.7 `case`

```
case_expr   ::= 'case' expr 'of' block1(alt)
alt         ::= pattern ( '->' expr | case_guard+ )
              | pattern "impossible"
case_guard  ::= '|' range '->' expr
```

The alternatives are tried in order (§7, §11). A guard in a `case` is a
`range` (anything short of `->`, so neither an annotation nor an arrow
without parentheses). `C x impossible` says no value can match. `of`
heralds a layout block (§3): on one line with more after it, write the
braces, `case e of { 1 -> a; _ -> b }`.

### 4.5.8 `cocase`

```
cocase_expr ::= 'cocase' ( '{' co_alts '}' | '⟨{⟩' co_alts '⟨}⟩' )?
co_alts     ::= ( co_alt ( SEMI co_alt )* SEMI? )?
co_alt      ::= ( UPPER_IDENT | QUAL_UPPER ) apat* ( '->' expr | case_guard+ )
```

A value of a codata type by what each destructor gives (§7, §11). With no
alternatives it is the value of a codata type with no destructors.

### 4.5.9 `if`

```
if_expr     ::= 'if' expr 'then' expr 'else' expr
```

`if c then a else b` is `case c of True -> a; False -> b`.

### 4.5.10 Records

```
record_lit  ::= ( UPPER_IDENT | QUAL_UPPER ) '{' field_values '}'
record_upd  ::= '{' expr '|' field_values '}'
field_values ::= ( commas(field_value) ','? )?
field_value ::= LOWER_IDENT ( '=' expr )?
projection  ::= proj '.' ( LOWER_IDENT | UPPER_IDENT | QUAL_UPPER )
```

- `P { x = 1, y = 2 }` builds a record of type `P`, its fields in any
  order; `P { x }` is `P { x = x }` (a **pun**). A path to the type,
  `Geo.Point { … }`, works too.
- `{ e | x = 3 }` is `e` with the field `x` replaced; `{ e | x, y = 2 }`
  may pun, but an update of one field only by a pun, `{ e | x }`, or of no
  field, is a parse error (`a record update says what a field becomes`):
  `{ e | x }` is a row with a tail (§4.7.3) when it parses as one.
- `e.x` reads the field `x`; `e.D` applies the destructor `D` of a codata
  value; both chain, `p.pos.x`, `s.Tail.Head` (the lexer reads `Tail.Head`
  as one `QUAL_UPPER`, which is split into its segments). What the field
  or destructor is is §5.5.6.

### 4.5.11 Handlers

```
handle_expr ::= 'handle' expr 'with' block1(clause)
clause      ::= LOWER_IDENT clause_param* '->' expr
clause_param ::= binder_name | '(' binder_name+ annotation ')'
```

`handle e with return x -> a; op x k -> b` handles the effects of `e`
(§9). A clause whose name is `return` gives what the value of `e` becomes;
any other clause handles the operation it names, binding the operation's
argument and the continuation. A parameter may be annotated as a lambda's,
`op (x : [0] A) k -> b`. `handle` is a keyword only where `with` follows
its expression (§3): `handle x` with no `with` is the name `handle`
applied to `x`. A handler directly inside another's expression is
parenthesised: `handle (handle e with …) with …`.

### 4.5.12 Sequences and arrays

```
seq_lit     ::= '#' '[' ( commas(expr) )? ']'
array_lit   ::= '#' '[' expr ( ';' expr )* ';'? ']'
              | '#' '[' ';' ']'
```

`#[a, b, c]` is a **sequence**: built with the constructors of whatever
sequence type is expected (`List`, a `@seq` type, or a type with a
`Sequence` instance; §11). `#[a; b; c]` is an **array** literal, always of
type `Array a`; `#[x;]` has one element, and `#[;]` is the empty array.
Mixing the separators (`an array's elements are separated by ;, a
sequence's by ,`), doubling one, or a leading separator other than `#[;]`
is a parse error. `#` and `[` are separate tokens; the formatter writes
them together. The separators here are the explicit `;` only.

### 4.5.13 Atoms

```
proj        ::= atom ( '.' ( LOWER_IDENT | UPPER_IDENT | QUAL_UPPER ) )*
atom        ::= interpolated
              | record_lit
              | record_upd
              | 'Type'
              | '_'                                   -- a hole
              | GOAL                                  -- a named goal, ?name
              | '?'                                   -- decided, not built [D-4.3]
              | '∞'
              | literal
              | LOWER_IDENT | UPPER_IDENT | QUAL_UPPER | QUAL_LOWER
              | '(' OP ')'                            -- an operator as a function
              | '(' chain_op expr ')'                 -- a right section
              | '(' commas(expr) chain_op? ')'        -- parentheses, a tuple, a left section
              | '[' expr ']'                          -- a box, or a grade
              | seq_lit | array_lit
              | '[' ']'                               -- the grade [0..∞]
literal     ::= INT | FLOAT | STRING | CHAR | "True" | "False" | '(' ')'
interpolated ::= INTERP_START hole ( INTERP_MID hole )* INTERP_END
hole        ::= expr ':?'?
```

(`"True"` and `"False"` here are `UPPER_IDENT` tokens with that text.)

- **Names.** A variable, a constructor or a type, maybe qualified
  (`Nat.Z`, `M.double`). What it refers to is §5.
- **Tuples.** `(a)` is `a`; `(a, b, c)` is `Pair a (Pair b c)`, the
  prelude's `Pair` whatever else is called that (§5.5.8), nesting to the
  right: in a term, a pattern or a type alike.
- **Sections.** `(op e)` is `\x -> x op e`, and `(e op)` is `\x -> e op x`,
  where `x` is a fresh name; the operand is everything on its side of the
  operator, so `(* 2 + 3)` is `\x -> x * (2 + 3)`. `(- 1)` is a section,
  and `(-1)` a negative literal (§4.1.5). A section of a tuple, `(a, b +)`,
  is a parse error.
- **Boxes and grades.** `[e]` is promotion; juxtaposed to a type, `A [r]`
  is the graded modality (§4.7.4). `[]` alone is `[0..∞]`.
- **`Type`.** `Type` is the universe `Type 0`; `Type 1` is `Type` applied
  to `1`, read as a universe by the checker (§7).
- **Holes and goals.** `_` is a hole the checker fills (a metavariable);
  `?name` is a named goal (§7, §11). A bare `?` is to be a goal too, named
  after the definition it is in, every bare `?` of one definition being
  one goal (decided by Chris, 2026-12-24); no implementation reads it yet:
  `?` alone lexes as an `OP`, and is a parse error where an expression is
  expected **[D-4.3]**.
- **Interpolation.** `"a ${x} b ${y:?}"` is `"a " ++ display x ++ " b " ++
  debug y`, with no empty pieces, where `display`, `debug` and `++` are the
  prelude's whatever else is in scope by those names (§5.5.8); a hole
  ending in `:?` is `debug`ged, any other `display`ed.

### 4.5.14 Macro calls and `includeStr` (token level)

```
macro_call  ::= ( LOWER_IDENT | QUAL_LOWER ) '!' ( '(' toks ')' | '[' toks ']' | '{' toks '}' )
```

A **macro call** is a lower-case name, possibly qualified, a `!` that
**touches** it (no space between), and a bracketed run of tokens balanced
in `()[]{}`. It is recognised on the laid-out tokens and replaced before
parsing (§13): where an item starts (first in the module, or after a
`SEMI` or `⟨{⟩`) by the items it writes; anywhere else by what it writes,
in parentheses. The outermost call is expanded; a call inside another's
brackets is that macro's to pass on.

`includeStr "path"` is the text of a file, read while the program is
compiled. It is no syntax of its own: it parses as the application of the
name `includeStr` to a `STRING` literal, and is recognised by the renamer
when nothing named `includeStr` is in scope (§5.5.8, §13).

## 4.6 Patterns

```
pattern     ::= p_operand ( '::' p_operand )*          -- `::` to the right
p_operand   ::= p_head apat+ | apat
p_head      ::= UPPER_IDENT | QUAL_UPPER | LOWER_IDENT | QUAL_LOWER
apat        ::= LOWER_IDENT '@' apat                   -- as-pattern; `@` not followed by '{'
              | '{' pattern '}'                        -- the next implicit argument
              | '@' '{' pattern '}'                    -- the next auto argument
              | literal                                -- 3, "s", 'c', True, (), -1
              | '_'
              | LOWER_IDENT                            -- a variable
              | ( UPPER_IDENT | QUAL_UPPER ) '{' ( commas(pfield) ','? )? '}'
              | UPPER_IDENT | QUAL_UPPER               -- a constructor with no arguments
              | QUAL_LOWER                             -- a @match_pattern definition, qualified
              | '.' ( LOWER_IDENT | UPPER_IDENT | QUAL_UPPER | '(' expr ')' )  -- a dot pattern
              | '[' LOWER_IDENT ']'                    -- open a box
              | '#' '[' ( commas(pattern) )? ']'       -- a sequence
              | '(' commas(pattern) ')'                -- parentheses, a tuple
pfield      ::= LOWER_IDENT ( '=' pattern )?
```

- `C p q` matches a constructor and its explicit fields; `x :: xs` is
  `(::) x xs`, grouping to the right. A constructor operator other than
  `::` is not infix in a pattern. A pattern head may be lower-case: a
  definition marked `@match_pattern` applied to patterns, which only the
  renamer can tell from a variable (§5.5.7).
- `x@p` matches `p` and names the whole. (`x @{p}` with a space or not, an
  `@` followed by `{`, is `x` and then the auto pattern `@{p}`.)
- `{p}` matches the next implicit argument against `p`, `@{p}` the next
  auto one (only among an equation's or a lambda's own patterns, §11).
- `.e` is a **dot pattern**: whatever matching has already worked out must
  be here, and it is `e` (§7).
- `P { x = p, y }` matches a record; `y` alone is `y = y`; fields not named
  match anything.
- `#[p, q]` matches a sequence of exactly these elements. An array pattern
  `#[p; q]` is a parse error (`array patterns are not supported yet`).
- Literals include negative numbers (§4.1.5) and `()`.
- In a lambda or an equation of one clause, a parameter may also be
  `(x : [r] A)` or `[x]` (§4.4.2, §4.5.5); in a definition by matching
  these are refused by the renamer (§5.12).
- The projection pattern `.D` of a copattern equation (§4.4.3) is made by
  the parser, never written as an `apat`.

## 4.7 Types, grades and rows

Types and terms share one grammar: a type is an `expr`, and which
expressions are types is the checker's to say (§7). This section gives the
forms that are only, or mostly, types.

### 4.7.1 Computation types

```
comp_type   ::= expr ( '!' row )?
row         ::= brace_row | row_atom row_atom*
brace_row   ::= '{' ( commas(expr) )? ( '|' expr )? '}'
row_atom    ::= UPPER_IDENT | QUAL_UPPER | QUAL_LOWER | LOWER_IDENT | '(' ')'
              | '(' commas(expr) ')'
```

`B ! E` is a computation that gives a `B` and may perform the effects in
`E` (§9). It is written only after an arrow (`A -> B ! E`), as the type of
a signature, an inline type or a result type. In `A -> B -> C ! E` the row
belongs to the innermost codomain: `A -> (B -> (C ! E))`. A row is braced,
`{Log, Div}`, `{Log | e}` with a tail, `{}` for none; or a single effect,
`Div`, `State Int`, an application of row atoms.

### 4.7.2 Binders

`(x : A) -> B`, `{x : A} -> B`, `{auto x : A} -> B`, `A -> B`, `C a => B`:
§4.5.1. An implicit binder is erased (grade `0`) unless it carries a grade,
`{a : [1] Type}` (§8). In a signature, a lower-case name mentioned and not
bound is bound implicitly in front (§5.10.4).

### 4.7.3 Rows

A row in braces as an atom of a type: `{Log, Div}`, `{Log | e}`, `{}`
(§4.5.4 for a row as an argument). A row and a record update share the
brace-and-bar shape: `{ e | x = v, … }` is an update when its fields parse
(§4.5.10), and otherwise a row.

### 4.7.4 Grades and boxes

Grades are expressions too (§8): `0`, `1`, `2`, `ω` written `[]` or
`0..∞`, `lo .. hi`, `∞`/`inf`, `r + s`, `r * s`, variables. `A [r]` is `A`
applied to the box `[r]`: the parser cannot tell this from an application
to a promoted term, and the checker reads it as the graded modality when
`A` is a type (§8). `A []` is `A [0..∞]`.

### 4.7.5 Universes

`Type` is `Type 0`; `Type n` is `Type` applied to `n` (§7).

## 4.8 Programs as trees

The grammar's tree is the surface syntax of `compiler/idyllic-ast`
(`Program`, `Decl`, `Term`, `Pat`, `Rhs`). Several forms above are not
nodes of their own but are read as other forms as they are parsed, and
nothing after the parser sees the difference:

| Written | Read as |
| --- | --- |
| `a op b` | `op a b` (§4.5.3) |
| `a and b`, `a or b` | `if a then b else False`, `if a then True else b` |
| `if c then a else b` | `case c of True -> a; False -> b` |
| `(a, b, c)` | `Pair a (Pair b c)` |
| `(op e)`, `(e op)` | `\x -> x op e`, `\x -> e op x` |
| `"a ${x}"` | `"a " ++ display x` |
| `C a => B` | `{auto _ : C a} -> B` |
| `\p -> e` (p not a name) | `\x -> case x of p -> e` |
| `let p = e` (p not a name) | `case e of p -> …` |
| `effect E a = r` | `E = \(a : [] Type) -> r` |
| `record`, `trait`, `instance`, `@derive` | data types, records and definitions (§11) |

## 4.9 Operators and fixity

### 4.9.1 The built-in fixities

A **fixity** is an associativity (`infixl`, `infixr`, `infix`) and a level
from 0 (loosest) to 9; application is tighter than every level. A fixity
belongs to an operator's **spelling**, not to a definition of it.

| Operators | Fixity |
| --- | --- |
| `*` `/` `%` | `infixl 7` |
| `+` `-` | `infixl 6` |
| `::` `++` | `infixr 5` |
| `==` `!=` `<` `>` `<=` `>=` | `infix 4` |
| `and` | `infixr 3` |
| `or` | `infixr 2` |
| `\|>` | `infixl 1` |
| `<\|` | `infixr 0` |
| `>>` | `infixl 9` |
| `<<` | `infixr 9` |
| any other `OP`, `CON_OP` or `BACKTICK` that no declaration names | `infixl 9` |

The built-in fixities are fixed: a declaration may repeat one but not
change it (`the fixity of + cannot change`). `|>` and `<|` are the
prelude's pipes (`x |> f` is `f x`, `f <| x` is `f x`), and `>>` and `<<`
its composition (`f >> g` is `\x -> g (f x)`, and so is `g << f`;
§11.3.4); their fixity is built in so that a file read alone groups them
as a program does **[D-4.8]**.

**Example.** `>>` and `<<` are tighter than every other operator and
looser only than application, so `3 |> inc >> double` is
`3 |> (inc >> double)`, and `inc >> double 3` is `inc >> (double 3)`.
Being of one level with different associativities, they do not chain:
`f >> g << h` is refused (`>> is infixl 9 and << is infixr 9, which do not
group the same way`), and so is either one beside an undeclared operator
or a name in backticks (`infixl 9`) when it is `<<`.

### 4.9.2 Fixity declarations

```
fixity_decl ::= ( "infixl" | "infixr" | "infix" ) INT commas(fixity_op)
fixity_op   ::= OP | CON_OP | BACKTICK | '(' ( OP | CON_OP | BACKTICK ) ')'
```

`infixl 6 <+>, <->` gives both operators that fixity. The level must be
from 0 to 9 (`a fixity's level is from 0 to 9`). The three words are
keywords only first in an item and directly before an `INT`.

**When fixity is resolved.** Before a module is parsed, the fixity
declarations are read off the laid-out tokens (an `"infixl"`, `"infixr"`
or `"infix"` where an item starts — first in a block or after a `SEMI` —
followed by an `INT` from 0 to 9 and operators) and gathered into one
table. A fixity declared in module *M* of package *P* holds:

1. in *M*, before the declaration as well as after it;
2. in every module of *P* that imports *M*, directly or through other
   modules (precisely: in every module whose *part*, the strongly
   connected component of the package's import graph it is in (§5.3.3),
   is or reaches *M*'s part); and
3. in every module of every package that depends on *P*, directly or
   transitively, whatever its `use`s say. The prelude's package, `Std`,
   is a dependency of every package (§5.4).

A declaration may stand anywhere an item may, including inside a
`module_block`; it introduces no name and is no part of the program's
tree. A `@cfg` on a fixity declaration is an error: operators are grouped
before any condition is read. Two declarations of one operator that
disagree, among those that hold in a module, are an error (`two fixities
for <+>`); two that agree are one. An operator with no declaration that
holds is `infixl 9`.

**Note.** Rule 2 is what the Rust pipeline does when it builds a package
part by part. When it reads a package whole — under `idyll test`, for
`--extract`, or when a module written inside a file has a path another
module has — every module is parsed
with the declarations of **all** the package's modules, so a module that
does not import *M* may group *M*'s operator differently in a test build
than in an ordinary build **[D-4.4]**.

### 4.9.3 Grouping

Let a chain be `e₀ op₁ e₁ op₂ … opₙ eₙ` with fixities `fᵢ = (assocᵢ,
levelᵢ)`. It is grouped by **precedence climbing**:

- An operator of a higher level binds tighter: its operands are grouped
  first.
- Two adjacent operators of the same level group together only if both
  are `infixl` (to the left: `(a - b) - c`) or both are `infixr` (to the
  right: `a :: (b :: c)`).
- Two adjacent operators of the same level that are both `infix`, or that
  have different associativities, are an error: `== and == are both infix
  4, and do not chain: write parentheses`; `<+> is infixl 6 and <-> is
  infixr 6, which do not group the same way`. (The chain is then read as
  if it grouped to the left, so that one error is reported.)

Formally, define `group(lhs, min)` over the remaining operators:

```
group(lhs, min):
  while the next operator op has level(op) ≥ min:
    take op and its right operand rhs
    while the next operator op' exists:
      if level(op') > level(op):           rhs := group(rhs, level(op) + 1)
      else if level(op') = level(op):
        if assoc(op) = assoc(op') = right: rhs := group(rhs, level(op))
        else if assoc(op) = assoc(op') = left: break
        else: error
      else: break
    lhs := lhs op rhs
  return lhs
```

and the chain is `group(e₀, 0)`. A backtick name is grouped as an
operator: `` 2 `plus` 3 * 4 `` is `(plus 2 3) * 4`, `` `plus` `` being
`infixl 9` unless declared.

## 4.10 Ambiguities and how they are resolved

Each of these is settled as stated; conformance tests in
`conformance/04-syntax/` exercise most.

1. **Telescope or arrow.** `(x : A) -> B` is a telescope; `(e) -> B`,
   whose parenthesis is not names and a colon, is an arrow from `e`. The
   telescope is tried first (§4.5.1).
2. **Grades or a type.** In `(x : (s, r) A)` the parenthesised pair is
   grades when a type follows it; otherwise the annotation has no grades
   (§4.5.1).
3. **Record literal or implicit argument.** `C {x}` and `C {x = e}`, after
   an upper-case name, are record literals (a pun, in the first). To give
   a constructor an implicit argument that is a bare lower-case name, write
   `C {(x)}`. `C {Int}` is an implicit argument, since `Int` is no field
   name.
4. **Record update or row.** `{ e | x = v }` is an update; `{ e | x }` and
   `{Log | e}` are rows with a tail (§4.5.10).
5. **Implicit argument or row.** `T {E}` is an implicit argument the
   checker may read as a one-effect row; `T {}` and `T {E, F}` are rows.
6. **Box or modality.** `A [r]` is an application in the grammar; the
   checker decides (§4.7.4).
7. **Upper-case signature or annotation.** `T : K` as an item is an
   annotation the module reads as a signature unless it is the root's last
   item (§4.4.1).
8. **`impossible`.** As the last parameter of an equation with no
   right-hand side, or the last argument of a `case` alternative's
   constructor pattern with no arrow, it says the case cannot happen;
   anywhere else it is a name (§4.4.2).
9. **As-pattern or auto pattern.** `x@p` is an as-pattern unless the `@`
   is followed by `{`, when it is `x` then `@{p}` (§4.6).
10. **Dot pattern or projection.** `.e` at the start of a pattern is a dot
    pattern; `e.x` after an expression is a projection; in a copattern
    left-hand side, `.D` after a closing parenthesis or the defined name is
    a destructor (§4.4.3). `Nat.Z` written with no spaces is one
    `QUAL_UPPER` token, never a dot pattern (§2).
11. **Negative literal or subtraction.** §4.1.5.
12. **Section or negative literal.** `(- 1)` is a section, `(-1)` a
    literal (§4.1.5).
13. **Macro call or effect row.** `b!{E}` with no space after `b` is a
    macro call (§4.5.14); a row after a lower-case type is written `b !
    {E}` or `b ! E`.
14. **`of` and `handle` as names.** §3; `case of x of` is a `case` on the
    name `of`.
15. **`let [x] = e`.** The box form is tried before a `let` block; a
    `let` whose first line binds `[x]` is the box form, and binds nothing
    else.
16. **Equation or signature.** `x : A = e` and `x : A` share a prefix; the
    equation is tried first and gives way at the missing `=` (§4.4).
17. **Commit points.** Once an equation's `=`, `|` or `with`, or a `case`
    alternative's `->` or `|`, has been read, the alternative is committed:
    a later error is reported there, not by backtracking into another
    alternative.
18. **Pattern head.** In `f x y` as a pattern, `f` is a constructor if it
    is upper-case, and a `@match_pattern` definition applied to `x y` if it
    is lower-case (§4.6, §5.5.7). A lower-case name alone is a variable
    unless it names a `@match_pattern` definition in scope.

## 4.11 Limits

- **Depth.** A program that nests deeper than **24 000** is refused with
  a diagnostic, `this nests more than 24000 deep`, before any later pass
  recurses on it. Depth counts what the later passes see: an operator
  chain groups into a tree as deep as it is long, an application `f a b c`
  is a spine as long as its arguments, and a sequence literal of *n*
  elements is *n* deep. (Both implementations, `idyllic-parser/src/depth.rs`
  and `IdyllBoot/src/Depth.idl`.)
- **`with` depth.** At most 4 nested `with`s (§4.4.4).
- **Integer literals.** At most 64 bits, after negation (§4.1.5).

## Sources

- `compiler/idyllic-parser/src/lib.rs` (the grammar: `top`, `attributed`,
  `build`, `decl_with`, `with_rhs`, `data`, `record`, `trait_decl`,
  `instance`, `effect`, `use_item`, `term`, `apattern`, `pattern`,
  `seq_items`, `negative_literals`, `section`, `tuple_term`,
  `constrained`, `interpolation`), `fixity.rs`, `cfg.rs`, `depth.rs`.
- `compiler/idyllic-ast/src/lib.rs` (the tree).
- `compiler/idyllic-lexer/src/token.rs`, `keyword.rs` (tokens, reserved and
  soft words).
- `compiler/idyllic/src/macros.rs` (macro declarations and calls on tokens).
- `compiler/idyllic-rename/src/lib.rs` (`includeStr`, `#display`,
  `#append`).
- `IdyllBoot/src/Parse.idl`, `Items.idl`, `Syntax.idl`, `Depth.idl` (the
  bootstrap's port of the parser, rule for rule; checked against the Rust
  parser by `compiler/idyllic/tests/boot.rs`).
- `TUTORIAL.md`: Operators, Declarations, Attributes, Let bindings, Layout,
  Syntax reference, Macros, Embedding a file.
- `docs/VIEWS.md`, `docs/CODATA.md`, `docs/MACROS.md`, `docs/STYLE.md`
  (non-normative).
