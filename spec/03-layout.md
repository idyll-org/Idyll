# 3. The layout rule

**Status: draft.**

Idyll, like Haskell, groups by indentation. After the keywords `let`,
`where`, `of`, `with` and `cocase`, the column of the first token after
the keyword sets the column of a **block**: a line starting in that column
begins a new item, a line further right continues the item, a line further
left ends the block. This chapter says exactly how: it defines a function
from the lexer's tokens (§2) to a token sequence in which each block is
written out with the virtual tokens `⟨{⟩`, `⟨;⟩` and `⟨}⟩`, which the
grammar of chapter 4 reads as it reads the explicit `{`, `;` and `}`.

The presentation follows the Haskell 2010 Report, §10.3: the tokens are
first **marked** with the columns that matter (§3.3), and a function *L*
then reads the marked stream with a stack of open blocks (§3.4). The rule
differs from Haskell's in ways listed in §3.8.1; the most important is that
there is **no parse-error(t) rule**: layout never consults the parser.
Instead `in`, `)`, `]` and `,` close blocks by themselves.

## 3.1 Where layout stands

A module's text goes through these steps, in order:

1. **Lexing** (§2), giving tokens with their spans, `NEWLINE`s among them.
2. **`of` as a name** (§3.2.1, Lay-Of).
3. **Marking** (§3.3): block markers `{n}` and line markers `⟨n⟩` are
   inserted, and the `NEWLINE`s are consumed.
4. **The layout function** *L* (§3.4–§3.5), which inserts `⟨{⟩`, `⟨;⟩`,
   `⟨}⟩`.
5. **`handle` as a name** (§3.6, Lay-Handle).
6. Then, outside this chapter: macro expansion (§13), negative literals
   (§2.8.4), and the grammar (§4).

$$
\mathit{layout}(\bar\tau) \;=\; \mathit{Handle}\big(\langle\{\rangle : L(M(\mathit{Of}(\bar\tau)),\ [\,\mathsf{Lay}(1, -)\,])\big)
\;\textsf{(Lay-Init)}
$$

The whole module is one block, at column **1** (not, as in Haskell, at the
column of its first token), written out as `⟨{⟩ … ⟨}⟩`. Its items are the
module's declarations, and a line that starts in column 1 begins a new one.

**3.1.1 Agreement.** The Rust pass (`compiler/idyllic-layout`) and
IdyllBoot's (`IdyllBoot/src/Layout.idl`, a port of it) implement the same
algorithm, and are compared token for token on every program of the test
corpora, among them `compiler/idyllic/tests/corpus/exhaustive.txt`, which
combines the heralds, `in`, braces and indentation exhaustively
(`compiler/idyllic/tests/boot.rs`, `boot_lexes_and_lays_out_as_this_compiler_does`).
IdyllBoot counts layout errors where the Rust pass reports each one (§3.7).

## 3.2 Input

**3.2.1 `of` as a name (Lay-Of).** The lexer makes every `of` the
reserved word (§2.5.2). Before marking, each `of` that does not end a
`case`'s scrutinee is made the name `of` (`LOWER_IDENT`), so that only a
`case`'s `of` opens a block.

The tokens are read from left to right, `NEWLINE`s skipped, keeping a
depth *d* (the number of `(`, `[`, `{` open), a stack *W* of the depths of
the `case`s still waiting for their `of`, and the previous token *p*:

- `case`: push *d* on *W*.
- `of`: it is the keyword if *p* is neither `case` nor `.` and the top of
  *W* is *d*; then pop *W*. Otherwise it becomes the name `of`.
- `(`, `[`, `{`: *d* := *d* + 1.
- `)`, `]`, `}`: *d* := max(*d* − 1, 0), and pop from *W* every depth
  greater than *d* (a `case` in brackets just closed waits no more).

*p* is the token as rewritten (a renamed `of` is a `LOWER_IDENT`). So
`case of x of` is a `case` on `of x`, `case r.of of` a `case` on the field
`of` of `r`, and a name `of` elsewhere in a scrutinee goes in parentheses,
`case f (of x) of`.

$$
\dfrac{\tau_i = \texttt{of} \qquad \tau_{i-1} \notin \{\texttt{case}, \texttt{.}\} \qquad \mathrm{top}(W) = d}
      {\tau_i \text{ stays the keyword } \texttt{of}}
\;\textsf{(Lay-Of)}
$$

**3.2.2 Columns.** The column of a token is that of its first byte
(§2.1.3): bytes from the start of its line, from 1. A tab is one column
and a character of *k* UTF-8 bytes is *k* columns, so indentation that
mixes tabs and spaces, or a line with non-ASCII text before a block's first
token, may lay out otherwise than an editor shows it **[D-3.2]**. Lines end
where the lexer's `NEWLINE`s do (CR LF, LF, CR, FF), and a leading BOM is
on no column.

## 3.3 Marking

Marking reads the token sequence τ₁ … τₖ (after Lay-Of) and gives a
sequence of **items**: tokens, **block markers** `{n}^κ` and **line
markers** `⟨n⟩`. A block marker says that a block opens here at column
*n*; κ is `let` for a block opened by `let` and `−` otherwise (it records
whether `in` closes the block). A line marker says that a line starts here
at column *n*. Write `first(i)` for the least *j* > *i* with τⱼ ≠
`NEWLINE`, if there is one.

**3.3.1 Heralds.** The **heralds** are `let`, `where`, `of`, `with` and
`cocase` (`with` subject to §3.3.2–§3.3.3). `module … where`, `data …
where`, `codata … where`, `effect … where`, `trait … where`, `instance …
where` and `macro … where` open their blocks by their `where`; a handler's
clauses by its `with`; a `case`'s alternatives by its `of`; a copattern
value's alternatives by its `cocase`. Nothing else opens a block: there is
no `do`.

When a herald τᵢ is marked (Lay-Mark-Herald), with κ = `let` if τᵢ = `let`
and `−` otherwise:

1. If τᵢ is the last token: a `let` gets `{0}^let` after it (an error,
   §3.4); any other herald gets nothing.
2. If τᵢ₊₁ is `{`, the block is written out by hand and gets no marker.
   This looks at the very next token: a `{` on a later line does not count
   **[D-3.3]**.
3. Otherwise, if `first(i)` does not exist (only line ends follow), the
   herald gets `{0}^κ`. If *f* = `first(i)` exists, the `NEWLINE`s τᵢ₊₁ …
   τ_{f−1} are deleted and `{col(τ_f)}^κ` is put before τ_f. Marking then
   goes on **at τ_f** for a `let` (so that a herald there is marked:
   `let x = let y …` ), and **after τ_f** for every other herald: the
   first token of a `where`, `of`, `with` or `cocase` block is taken as it
   is, neither marked as a herald nor counted by §3.3.3.

$$
\dfrac{\tau_i \in \{\texttt{let},\texttt{where},\texttt{of},\texttt{cocase}\} \cup \mathit{HandlerWith} \qquad \tau_{i+1} \neq \texttt{\{} \qquad f = \mathit{first}(i)}
      {\tau_i\;\texttt{NEWLINE}^{*}\;\tau_f \;\mapsto\; \tau_i\;\{\mathrm{col}(\tau_f)\}^{\kappa}\;\tau_f}
\;\textsf{(Lay-Mark-Herald)}
$$

**3.3.2 An equation's `with`.** A `with` that ends an equation's left-hand
side, `half n with parity n` (a view, §11.13), opens the block of the
equations under it. A `with` τᵢ is an **equation's** when no `handle` is
waiting for a `with` (§3.3.3) and `eqWith(i)` holds: the tokens from the
last `NEWLINE` before τᵢ (or the start) up to τᵢ, exclusive, are not empty,
none of them is `=`, `->`, `<-` or `handle`, and among them the closing
brackets `)`, `]`, `}` are exactly as many as the opening ones `(`, `[`,
`{`.

An equation's `with` is marked so (Lay-Mark-With):

1. Its **scrutinee** runs to the end of the line: the tokens after τᵢ up
   to the first `NEWLINE` not inside brackets (counting `(`, `[`, `{` up
   and `)`, `]`, `}` down, never below 0) are copied unexamined. A herald
   among them opens no block, and a `handle` among them is not counted.
2. Let *f* be the first token after that `NEWLINE` that is not a
   `NEWLINE`. If *f* exists and is not `{`, the `NEWLINE`s before it are
   deleted, `{col(τ_f)}^−` is put before τ_f, and τ_f is taken as it is
   (as for a `where`). Otherwise (a `{`, or the end) nothing is put, and
   the `NEWLINE`s are left for §3.3.4.

$$
\dfrac{\tau_i = \texttt{with} \qquad h = 0 \qquad \mathit{eqWith}(i) \qquad \tau_{i+1} \cdots \tau_{j-1} \text{ the rest of the line} \qquad f = \mathit{first}(j-1) \qquad \tau_f \neq \texttt{\{}}
      {\tau_i\cdots\tau_{j-1}\;\texttt{NEWLINE}^{+}\;\tau_f \;\mapsto\; \tau_i\cdots\tau_{j-1}\;\{\mathrm{col}(\tau_f)\}^{-}\;\tau_f}
\;\textsf{(Lay-Mark-With)}
$$

**3.3.3 A handler's `with`.** Marking keeps a count *h* of the `handle`
tokens waiting for their `with`:

- *h* is reset to 0 at a token in column 1 that is the first token or comes
  right after a `NEWLINE` (a new top-level item);
- each `handle` token increases *h*;
- a `with` met while *h* > 0 decreases *h* and is a herald (§3.3.1): the
  handler's clauses are a block, `handle e with` and its clauses under it.

A `with` that is neither a handler's nor an equation's is a herald too.

$$
\dfrac{\tau_i = \texttt{with} \qquad h > 0}
      {\tau_i \in \mathit{HandlerWith},\quad h := h - 1}
\;\textsf{(Lay-Mark-Handle)}
$$

The count is of the `handle` tokens the lexer read, before §3.6 decides
which of them are names. A function named `handle` used earlier in the same
top-level item therefore makes an equation's `with` after it a handler's,
and its equations are not read as a view's **[D-3.4]**.

**3.3.4 Line markers.** After §3.3.1–§3.3.3, each `NEWLINE` directly
followed by a token τ is replaced by `⟨col(τ)⟩`; every other `NEWLINE`
(followed by another `NEWLINE`, or last) is deleted (Lay-Mark-Line). So a
blank line, or a line holding only a comment (which the lexer skipped),
begins nothing, whatever the comment's column. No `NEWLINE` is followed
by a block marker, and none survives marking.

$$
\dfrac{}{\texttt{NEWLINE}\;\tau \;\mapsto\; \langle \mathrm{col}(\tau)\rangle\;\tau}
\;\textsf{(Lay-Mark-Line)}
\qquad
\dfrac{}{\texttt{NEWLINE}\;\texttt{NEWLINE} \;\mapsto\; \texttt{NEWLINE}}
\;\textsf{(Lay-Mark-Blank)}
$$

As in Haskell, the first token of a block, which carries the block's
marker `{n}`, gets no line marker even when it starts a line: the
`NEWLINE`s between the herald and it were deleted in §3.3.1.

**3.3.5 Summary.** *M* is the function from τ₁ … τₖ to items that §3.3.1 –
§3.3.4 define, reading from left to right with the state *h*: at each
τᵢ, first the column-1 reset of *h*; then a `handle` (counted, copied); a
`with` with *h* > 0 (a herald); a `with` with `eqWith(i)` (Lay-Mark-With);
any other herald (Lay-Mark-Herald); any other token (copied). Then
Lay-Mark-Line and Lay-Mark-Blank on the result.

## 3.4 The layout function

**3.4.1 Contexts.** *L* reads the items with a stack of open **contexts**,
innermost first:

```
c ::= Lay(n, κ)          a laid-out block at column n ≥ 0; κ ∈ {let, −}
    | Exp(k, κ)          an explicit group, k ∈ {brace, seq, bracket, paren};
                         κ = let only for the brace of `let {`
```

`col(Lay(n, κ)) = n` and `col(Exp(k, κ)) = 0`. Inside an explicit group
layout is **suspended**: a line marker is compared only with the innermost
context, and every line is further right than column 0, so no line inside
`{ … }`, `#[ … ]`, `[ … ]` or `( … )` begins an item or closes anything of
its own. A block opened inside a group is laid out as usual (its context
is pushed on top), and the group's closing token closes it (Lay-Close-Group),
except for `}` (Lay-RBrace) **[D-3.1]**.

**3.4.2 The equations.** *L* is defined by the equations below. They are
tried in the order written; the first that applies is used. `t` is a
token, `ts` the remaining items, `ms` the stack below the top. `⚠E` marks
an error of §3.7 at that point; the output goes on as the equation says.

*End of input.*

$$
L([\,],\ \mathsf{Lay}(n,\kappa) : ms) = \langle\}\rangle : L([\,],\ ms)
\;\textsf{(Lay-1, Lay-End)}
$$

$$
L([\,],\ \mathsf{Exp}(k,\kappa) : ms) = L([\,],\ ms) \quad \text{if } k \in \{\mathsf{bracket}, \mathsf{paren}\}
\;\textsf{(Lay-2, Lay-End-Group)}
$$

$$
L([\,],\ \mathsf{Exp}(k,\kappa) : ms) = \text{⚠Lay-Err-End} \quad \text{if } k \in \{\mathsf{brace}, \mathsf{seq}\}
\;\textsf{(Lay-3, Lay-End-Error)}
$$

$$
L([\,],\ [\,]) = [\,]
\;\textsf{(Lay-4, Lay-End-Empty)}
$$

An unclosed `[` or `(` is left for the parser to report; an unclosed `{` or
`#[` is a layout error, and nothing more is closed after it.

*Line markers.*

$$
L(\langle n\rangle : ts,\ c : ms) = \langle;\rangle : L(ts,\ c : ms) \quad \text{if } n = \mathrm{col}(c)
\;\textsf{(Lay-5, Lay-Semi)}
$$

$$
L(\langle n\rangle : ts,\ c : ms) = L(ts,\ c : ms) \quad \text{if } n > \mathrm{col}(c)
\;\textsf{(Lay-6, Lay-Cont)}
$$

$$
L(\langle n\rangle : \texttt{in} : ts,\ \mathsf{Lay}(m,\mathsf{let}) : ms) = \langle\}\rangle : \texttt{in} : L(ts,\ ms) \quad \text{if } n < m
\;\textsf{(Lay-7, Lay-Close-In)}
$$

$$
L(\langle n\rangle : ts,\ \mathsf{Lay}(m,\kappa) : ms) = \langle\}\rangle : L(\langle n\rangle : ts,\ ms) \quad \text{if } n < m
\;\textsf{(Lay-8, Lay-Close)}
$$

$$
L(\langle n\rangle : ts,\ [\,]) = L(ts,\ [\,])
\;\textsf{(Lay-9, Lay-Line-Bottom)}
$$

A line left of the innermost block closes it, and is compared again with
the next block out (Lay-Close), so one line can close several blocks and
then begin an item of the block it lines up with. If the block closed is a
`let`'s and the line starts with `in`, the `in` is placed right after the
block's `⟨}⟩` and the line is done (Lay-Close-In): no `⟨;⟩` is put before
the `in`, wherever it stands relative to the blocks further out. Lay-Semi
also applies to an explicit group when *n* = 0, which happens only at the
end of input after a herald with nothing after it (Lay-Empty).

*Block markers.*

$$
L(\{n\}^{\kappa} : ts,\ c : ms) = \langle\{\rangle : L(ts,\ \mathsf{Lay}(n,\kappa) : c : ms) \quad \text{if } n > \mathrm{col}(c)
\;\textsf{(Lay-10, Lay-Open)}
$$

$$
L(\{n\}^{-} : ts,\ c : ms) = \langle\{\rangle : \langle\}\rangle : L(\langle n\rangle : ts,\ c : ms) \quad \text{if } n \le \mathrm{col}(c)
\;\textsf{(Lay-11, Lay-Empty)}
$$

$$
L(\{n\}^{\mathsf{let}} : ts,\ c : ms) = \text{⚠Lay-Err-Nested} : L(ts,\ ms) \quad \text{if } n \le \mathrm{col}(c)
\;\textsf{(Lay-12, Lay-Open-Let)}
$$

$$
L(\{n\}^{\kappa} : ts,\ [\,]) = \langle\{\rangle : L(ts,\ [\,\mathsf{Lay}(n,\kappa)\,]) \quad \text{if } n > 0
\;\textsf{(Lay-13, Lay-Open-Bottom)}
$$

$$
L(\{0\}^{\kappa} : ts,\ [\,]) = \langle\{\rangle : \langle\}\rangle : L(\langle 0\rangle : ts,\ [\,])
\;\textsf{(Lay-14, Lay-Empty-Bottom)}
$$

A block opens only further right than the context it is in. A block that
would open no further right is **empty**, `⟨{⟩⟨}⟩`, and its first token is
then read as the start of a line of the enclosing blocks (Lay-Empty): so
`data Void where` with the next declaration under it in column 1 is a
`data` with no constructors, then a new declaration. A `let`'s block must
hold something: one that would open no further right is an error
(Lay-Open-Let); so is a `let` at the very end of input (`{0}^let`).
Lay-Open-Bottom and Lay-Empty-Bottom are reached only after an error has
emptied the stack (Lay-Open-Let pops the enclosing context; this recovery
is the implementations' and is otherwise unspecified).

*Explicit braces.*

$$
L(\texttt{\}} : ts,\ \mathsf{Exp}(\mathsf{brace}, -) : ms) = \texttt{\}} : L(ts,\ ms)
\;\textsf{(Lay-15, Lay-RBrace)}
$$

$$
L(\texttt{\}} : ts,\ \mathsf{Exp}(\mathsf{brace}, \mathsf{let}) : ms) = \texttt{\}} : \texttt{in} : L(ts',\ ms) \quad \text{if } ts = \langle n_1\rangle \cdots \langle n_j\rangle : \texttt{in} : ts',\ j \ge 0
\;\textsf{(Lay-16, Lay-RBrace-In)}
$$

$$
L(\texttt{\}} : ts,\ \mathsf{Exp}(k,\kappa) : ms) = \texttt{\}} : L(ts,\ \mathsf{Exp}(k,\kappa) : ms) \quad \text{if } k \in \{\mathsf{seq},\mathsf{bracket},\mathsf{paren}\}
\;\textsf{(Lay-17, Lay-RBrace-Group)}
$$

$$
L(\texttt{\}} : ts,\ ms) = \text{⚠Lay-Err-Brace} : L(ts,\ ms) \quad \text{otherwise}
\;\textsf{(Lay-18, Lay-RBrace-Error)}
$$

$$
L(\texttt{let} : \texttt{\{} : ts,\ ms) = \texttt{let} : \texttt{\{} : L(ts,\ \mathsf{Exp}(\mathsf{brace},\mathsf{let}) : ms)
\;\textsf{(Lay-19, Lay-LetBrace)}
$$

$$
L(\texttt{\{} : ts,\ ms) = \texttt{\{} : L(ts,\ \mathsf{Exp}(\mathsf{brace},-) : ms)
\;\textsf{(Lay-20, Lay-Brace)}
$$

A `}` closes the explicit brace it matches. The brace of a `let {` must be
followed by its `in`, on the same line or a later one; the line markers in
between are dropped, so that `let { x = 1 }` and `in x` on the next line
are one expression (Lay-RBrace-In). A `}` inside `#[`, `[` or `(` is left
for the parser. Every other `}` is an error and is dropped, and the stack
is unchanged (Lay-RBrace-Error): a `}` after a `let {` block with no `in`,
a `}` that matches nothing, and **a `}` while a laid-out block opened
inside the braces is still open**, as in `P { y = case 3 of n -> n }`,
since a `}` closes no laid-out block **[D-3.1]**.

*Groups.*

$$
L(\texttt{\#} : \texttt{[} : ts,\ ms) = \texttt{\#} : \texttt{[} : L(ts,\ \mathsf{Exp}(\mathsf{seq},-) : ms)
\;\textsf{(Lay-21, Lay-Seq)}
$$

$$
L(\texttt{[} : ts,\ ms) = \texttt{[} : L(ts,\ \mathsf{Exp}(\mathsf{bracket},-) : ms)
\;\textsf{(Lay-22, Lay-Bracket)}
$$

$$
L(\texttt{(} : ts,\ ms) = \texttt{(} : L(ts,\ \mathsf{Exp}(\mathsf{paren},-) : ms)
\;\textsf{(Lay-23, Lay-Paren)}
$$

$$
L(t : ts,\ \mathsf{Lay}^{j} : \mathsf{Exp}(k,\kappa) : ms) = \langle\}\rangle^{j} : t : L(ts,\ ms) \quad \text{if } (t, k) \in \{(\texttt{]},\mathsf{seq}), (\texttt{]},\mathsf{bracket}), (\texttt{)},\mathsf{paren})\}
\;\textsf{(Lay-24, Lay-Close-Group)}
$$

$$
L(t : ts,\ ms) = t : L(ts,\ ms) \quad \text{if } t \in \{\texttt{]}, \texttt{)}\}
\;\textsf{(Lay-25, Lay-Group-Mismatch)}
$$

$$
L(\texttt{,} : ts,\ \mathsf{Lay}^{j} : \mathsf{Exp}(k,\kappa) : ms) = \langle\}\rangle^{j} : \texttt{,} : L(ts,\ \mathsf{Exp}(k,\kappa) : ms)
\;\textsf{(Lay-26, Lay-Comma)}
$$

Here `Lay^j` stands for *j* ≥ 0 laid-out contexts, and `Exp(k, κ)` is the
innermost explicit context. The `#` of Lay-Seq must be directly followed
by the `[` among the items (no line marker between). A `]` or `)` closes
the innermost explicit group if it is one that token closes, together with
every laid-out block opened inside it, as Haskell's parse-error(t) rule
would: `(case m of` with its alternatives on the lines after it, then
`)`, is one expression. A `]` or `)` that matches no innermost group is
left for the parser (Lay-Group-Mismatch). A `,` separates the items of the
group it is in, never of a laid-out block, so it closes the blocks opened
since its group's item began (Lay-Comma, for every kind of group, braces
included); with no explicit group open, a `,` is an ordinary token
(Lay-Token).

*`in`, and every other token.*

$$
L(\texttt{in} : ts,\ \mathsf{Lay}(m,\mathsf{let}) : ms) = \langle\}\rangle : \texttt{in} : L(ts,\ ms)
\;\textsf{(Lay-27, Lay-In)}
$$

$$
L(t : ts,\ ms) = t : L(ts,\ ms)
\;\textsf{(Lay-28, Lay-Token)}
$$

`in` closes a `let`'s block only when that block is the innermost context
(Lay-In). Inside any other block, or inside a group, it is an ordinary
token, which the parser then reads (and usually refuses) where it is.

## 3.5 Examples

**3.5.1** The bindings of a `let`, and the `in` under it:

```
x =                          «{» x =
  let a = 1                      let «{» a = 1
      b = 2                          «;» b = 2
  in a + b                       «}» in a + b «}»
```

`{7}^let` after `let` opens `Lay(7, let)` (Lay-Open); `⟨7⟩` before `b` is
a new binding (Lay-Semi); `⟨3⟩ in` closes the block and places the `in`
(Lay-Close-In). Each line of `x`'s body is right of column 1 (Lay-Cont).

**3.5.2** One line closing two blocks:

```
let y = case Just 1 of           let «{» y = case Just 1 of
      Just n -> n                  «{» Just n -> n
      Nothing -> 0                 «;» Nothing -> 0
in y                               «}» «}» in y
```

`⟨1⟩` is left of the `of` block (column 7): `⟨}⟩` (Lay-Close); it is left
of the `let` block (column 5), whose line starts with `in`: `⟨}⟩ in`
(Lay-Close-In).

**3.5.3** `in` on the same line closes only a `let` block that is
innermost. Here the `case` block is, so the `in` is read inside it:

```
let y = case 1 of n -> n in y    let «{» y = case 1 of «{» n -> n in y «}» «}»
```

which the parser refuses. Write the `case` in parentheses (`)` closes its
block, Lay-Close-Group) or put the `in` on a line of its own (§3.5.2).

**3.5.4** Groups:

```
(case 3 of n -> n, 2)            ( case 3 of «{» n -> n «}» , 2 )
P { x = case 3 of n -> n, y = 2 }   P { x = case 3 of «{» n -> n «}» , y = 2 }
P { y = case 3 of n -> n }       ⚠Lay-Err-Brace at the }                       [D-3.1]
```

**3.5.5** An empty block and a view:

```
data Void where                  «{» data Void where «{» «}»
f = 1                            «;» f = 1

half n with parity n             half n with parity n
  ... | Even k = k                 «{» ... | Even k = k
  ... | Odd k = k                  «;» ... | Odd k = k «}»
```

## 3.6 `handle` as a name (Lay-Handle)

The lexer makes every `handle` the reserved word (§2.5.2). After *L*, each
`handle` that does not start a handler is made the name `handle`
(`LOWER_IDENT`). A `handle` at position *i* of the laid-out tokens is a
**candidate** when

- it stands where a term starts: it is first, or the token before it is
  one of `=` `->` `<-` `(` `[` `{` `⟨{⟩` `;` `⟨;⟩` `,` `in` `then` `else`
  `if` `case`; and
- something that can start an expression follows it: there is a next
  token, and it is none of `with` `then` `else` `in` `of` `where` `and`
  `or` `->` `<-` `=>` `=` `:` `|` `!` `@` `,` `;` `.` `{` `⟨;⟩` `⟨}⟩` `)`
  `]` `}`, an `OP`, a `CON_OP` or a `BACKTICK`.

The tokens are then read from left to right with a depth *d* (each of `(`
`[` `{` `⟨{⟩` increases it, each of `)` `]` `}` `⟨}⟩` decreases it, never
below 0) and a stack of the candidates still waiting, each with the depth
it was met at:

- a candidate is pushed with the current *d*;
- a `with` makes the innermost waiting candidate a **keyword** if its
  depth is *d* (and pops it);
- `;`, `⟨;⟩` and `,` end an item: every waiting candidate of depth ≥ *d*
  is popped, unmatched;
- a closing token pops every waiting candidate of depth greater than the
  new *d*, unmatched.

$$
\dfrac{\tau_i = \texttt{handle} \text{ a candidate at depth } d \qquad \tau_j = \texttt{with} \text{ the first token after } \tau_i \text{ at depth } d \text{ that no inner candidate claims, before an item of depth} \le d \text{ ends}}
      {\tau_i \text{ stays the keyword } \texttt{handle}}
\;\textsf{(Lay-Handle)}
$$

Every `handle` not made a keyword so is the name `handle`. So `handle x`
with no `with` is the function `handle` applied to `x`; `handle handle x +
handle with ..` handles the expression `handle x + handle`; and a handler
written directly inside another's handled expression goes in parentheses,
`handle (handle e with ..) with ..`. `with` itself stays a keyword
everywhere. (Marking, §3.3.3, has already counted every `handle` token,
names included **[D-3.4]**.)

## 3.7 Errors

The layout rule refuses a program in three cases; a conforming
implementation must refuse it, and should report the error at the place
given. After an error the Rust pass goes on as the equations say (so that
later errors are found too); that recovery is not normative.

| Error | Equation | Where | Message (Rust) |
| --- | --- | --- | --- |
| Lay-Err-Nested: a `let` block no further right than the context it is in, or a `let` at the end of input | Lay-Open-Let | the `let` | "nested layout context: expected indentation greater than *m*, but got *n*" |
| Lay-Err-Brace: a `}` that closes nothing, that follows `let { … }` with no `in`, or that comes while a laid-out block inside its braces is open | Lay-RBrace-Error | the `}` | "unexpected closing brace" |
| Lay-Err-End: a `{` or `#[` still open at the end of input | Lay-End-Error | the last token | "not inside a layout context at end of input" |

Everything else that is wrong with the shape of a program (an item split
in two by a line in column 1, a `then` at the column of a block, an `in`
inside a `case` block) is not a layout error: layout inserts its virtual
tokens, and the parser refuses the result (§4). When the parser reports an
error at a virtual `⟨}⟩`, it reports it at the end of the last token
written before it, not at the next token (after blank lines and comments)
where the line marker was.

IdyllBoot counts these errors without messages, and refuses the same
programs.

## 3.8 Notes

**3.8.1 Differences from Haskell 2010.** (Informative.)

| Haskell 2010 §10.3 | Idyll |
| --- | --- |
| The module's block is at the column of its first lexeme. | It is at column 1 (Lay-Init). |
| Heralds: `let`, `where`, `do`, `of`. | `let`, `where`, `of`, `with`, `cocase`; no `do`. |
| An implicit block closes by the parse-error(t) rule as well as by dedenting. | No parse-error(t). A block closes by dedenting, by `in` (a `let` block on top), by the `)` or `]` of the group around it, by a `,` in a group, and at the end of input. |
| `{` after a herald, after any white space, makes the block explicit. | Only a `{` that is the very next token, on the same line [D-3.3]. |
| A block no further right than its context is empty, `{}`. | The same, except for a `let`, where it is an error. |
| Tabs align to multiples of 8. | A tab is one column; columns count bytes [D-3.2]. |
| `}` of an explicit block closes the implicit blocks inside it (by parse-error(t)). | It does not [D-3.1]. |

**3.8.2 `in`.** Because `in` closes only a `let` block that is innermost
(Lay-In, Lay-Close-In), a `let` whose bindings end with a `case` (or a
`where`, `with`, `cocase` block) on the same line as the `in` does not
parse; a `let` *inside* a `case` alternative does, since there the `let`
block is innermost when its `in` comes. TUTORIAL ("Layout") states the same
restriction. (The module documentation of `compiler/idyllic-layout/src/lib.rs`
states it the other way round, as a `let` inside a `case` alternative
needing braces; the code and TUTORIAL agree with this section.)

**3.8.3 Continuation lines.** Each line is compared only with the
innermost context. So a line that continues an item must be further right
than the column of the block the item is in, not merely than the item's
first token. A line beginning with `then`, `else`, `|`, `where` or an
operator is no exception: at the block's column it begins a new item, and
the program is then refused by the parser. Guards and a `where` are written
further right than their equation's first column; `in` may stand at any
column left of its `let` block's (Lay-Close-In), or on the `let`'s line.

**3.8.4 Explicit braces.** A block can always be written out:
`let { x = 1; y = 2 } in x`, `case x of { A -> 1; B -> 2 }`, `where { … }`,
`handle e with { … }`. Inside braces indentation does not matter; a laid-out
block opened inside them must be closed before the `}`, by a `,`, a `)` or
`]` around it, or a line left of it [D-3.1].

## Sources

- `compiler/idyllic-layout/src/lib.rs` (`herald_of`, `closes`,
  `mark_blocks`, `equation_with`, `mark_equation_with`, `mark_indents`,
  `Layouter::{indent, open, token, close_group, close_above,
  close_explicit, close_all}`, `LayoutError`),
  `compiler/idyllic-layout/src/contextual.rs` (`names_of`,
  `names_handle`, `term_starts_after`, `starts_no_expression`).
- `compiler/idyllic-span/src/lib.rs` (`LineIndex`: byte columns).
- `compiler/idyllic-parser/src/lib.rs` (`parse_tokens`: newlines dropped,
  the position of an error at a virtual `}`; the block forms of `top`,
  `let`, `case`, `cocase`, `handle`), `compiler/idyllic/src/pipeline.rs`
  (the order of the passes).
- `IdyllBoot/src/Layout.idl` (`markBlocks`, `equationWith`,
  `markEquationWith`, `markIndents`, `indent`, `open`, `token`,
  `closeExplicit`, `closeAll`, `namesOf`, `namesHandle`).
- `compiler/idyllic/tests/corpus/exhaustive.txt`, `handwritten.txt`;
  `compiler/idyllic/tests/boot.rs` (differential lexing and layout).
- `TUTORIAL.md`: "Layout", "Explicit braces", "Declarations", "Let
  bindings", "Guards", "`where`", "Views and `with`", "Syntax reference"
  (reserved words); `docs/STYLE.md` ("Blocks"); Haskell 2010 Report §10.3.
- The fuzz audit (`audit/fuzz.md`, FZ-8): CR line ends and byte columns,
  re-checked against the current code (CR and FF now end lines in
  `LineIndex` as in the lexer).
