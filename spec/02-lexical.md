# 2. Lexical structure

**Status: draft.**

This chapter says how the text of a module becomes a sequence of
**tokens**: which characters a module may hold (§2.1), how the text is cut
into tokens (§2.2), and what each class of token is: white space and
comments (§2.3), names (§2.4), keywords (§2.5), operators and punctuation
(§2.6), the special tokens (§2.7), numbers (§2.8), characters and strings
(§2.9) and strings with holes (§2.10). §2.11 says how a literate module
(`.lidl`) is read, §2.12 gathers the token classes in one table, and §2.13
lists the lexical errors.

The token sequence is the input of the layout rule (§3), which inserts the
virtual tokens `⟨{⟩`, `⟨;⟩` and `⟨}⟩` and drops the `NEWLINE` tokens; the
grammar of chapter 4 reads what layout leaves.

## 2.1 Source text

**2.1.1 Encoding.** The text of a module is a sequence of Unicode scalar
values, stored as UTF-8. A file that is not valid UTF-8 must be refused
before it is lexed.

A file may begin with one byte order mark, U+FEFF (the bytes EF BB BF). It
is not part of the module's text: it is no token, it takes no column
(§2.1.3), and nothing is said of it.

$$
\dfrac{s = \texttt{U+FEFF}\;s' \qquad s' \Rightarrow \bar\tau}
      {s \Rightarrow_{\mathrm{file}} \bar\tau}
\;\textsf{(L-Bom)}
\qquad
\dfrac{s \text{ does not begin with } \texttt{U+FEFF} \qquad s \Rightarrow \bar\tau}
      {s \Rightarrow_{\mathrm{file}} \bar\tau}
\;\textsf{(L-NoBom)}
$$

The judgment `s ⇒ τ̄` (the text *s* lexes to the tokens τ̄) is defined in
§2.2. A U+FEFF anywhere else is an unexpected character (§2.13).

**Note.** The byte offsets of tokens (§2.1.3) are offsets in the file, BOM
included, so that a diagnostic points into the file as written.

**2.1.2 Line ends.** Four character sequences end a line:

```
newline ::= U+000D U+000A        -- CR LF, one line end
          | U+000A               -- LF
          | U+000D               -- CR not followed by LF
          | U+000C               -- FF (form feed)
```

Each is one `NEWLINE` token (§2.2.3), so a file with CR LF, LF or CR line
ends lays out alike. A `NEWLINE` token is seen only by the layout rule
(§3), which turns it into a line marker or drops it.

**2.1.3 Positions, lines and columns.** Every token carries the **span**
of the text it was read from: the byte offset in the file of its first
byte and of the byte after its last. A **line** is the text between two
line ends (§2.1.2), or between the start of the file (after a BOM) and the
first line end, or between the last line end and the end of the file.
The **column** of a byte is one plus the number of bytes between the start
of its line and it. The column of a token is the column of its first byte.

Columns are counted in **bytes**, not characters: a tab (U+0009) is one
column, and a character that UTF-8 writes in *k* bytes is *k* columns
**[D-3.2]**. Lines and columns are 1-based. Only the layout rule (§3) gives
columns a meaning; elsewhere they serve diagnostics.

**2.1.4 Characters that change the direction of text.** The characters
U+202A–U+202E (embeddings and overrides) and U+2066–U+2069 (isolates) must
not occur in a comment, a string literal or a character literal: each is
an error (§2.13) there, because an editor may show the text around one in
another order than the compiler reads it. Anywhere else such a character
is an unexpected character, said once. Written as an escape in a string
(`"\u{202e}"`) it is allowed.

**2.1.5 Character classes.** The lexical grammar is written in the EBNF
of the README over **characters**, with these additions: `'a'..'z'` is any
character from the first to the second inclusive; `U+XXXX` is the
character of that code point; `ANY` is any character; `x - y` is any `x`
that is not a `y`.

```
lower      ::= 'a'..'z'
upper      ::= 'A'..'Z'
letter     ::= lower | upper
digit      ::= '0'..'9'
nonzero    ::= '1'..'9'
octit      ::= '0'..'7'
binit      ::= '0' | '1'
hexit      ::= digit | 'a'..'f' | 'A'..'F'
idchar     ::= letter | digit | '_' | "'"
opchar     ::= '!' | '$' | '%' | '&' | '*' | '+' | '.' | '/' | '<' | '='
             | '>' | '?' | '@' | '|' | '\' | '~' | ':' | '^' | '-'
lineend    ::= U+000A | U+000D | U+000C
linechar   ::= ANY - lineend
white      ::= U+0020 | U+0009 | U+0005 | U+000B
```

Every class but `linechar` and `ANY` is ASCII: names, numbers, operators
and punctuation are written in ASCII. Characters outside ASCII may occur
only in comments, in string and character literals, as the token `∞`
(§2.7.5), and as a leading BOM (§2.1.1). `white` holds U+0005 (ENQ) and
U+000B (VT) besides the space and the tab **[D-2.1]**; no other character
(no other Unicode space, no U+00A0) is white space.

## 2.2 Tokenization

**2.2.1 The token patterns.** Each token class of §2.12 is given by a
**pattern**, a regular language over characters, in §2.3–§2.9; the
string-with-holes tokens of §2.10 are read by a procedure of their own. The
patterns are listed, with their **priorities**, in §2.12.

**2.2.2 Longest match.** The text is read from left to right. At each
position the lexer takes the **longest** prefix of the remaining text that
matches some pattern; if several patterns match that longest prefix, the
one of highest priority is taken. The judgment `s ⇒ τ̄` reads: the text *s*
is the tokens τ̄, in order.

$$
\dfrac{}{\varepsilon \Rightarrow \varepsilon}
\;\textsf{(L-End)}
$$

$$
\dfrac{s = w\,s' \qquad w \in \mathit{White} \cup \mathit{Comment} \text{ is the longest match at } s \qquad s' \Rightarrow \bar\tau}
      {s \Rightarrow \bar\tau}
\;\textsf{(L-Skip)}
$$

$$
\dfrac{s = w\,s' \qquad w \in \mathcal{L}(P) \text{ is the longest match at } s,\ P \text{ of highest priority among those matching } w \qquad \neg\mathit{holed}(s) \qquad s' \Rightarrow \bar\tau}
      {s \Rightarrow \mathsf{tok}_P(w)\;\bar\tau}
\;\textsf{(L-Token)}
$$

$$
\dfrac{\mathit{holed}(s) \qquad s = w\,s' \qquad w \text{ read by §2.10.2 as } \bar\sigma \qquad s' \Rightarrow \bar\tau}
      {s \Rightarrow \bar\sigma\;\bar\tau}
\;\textsf{(L-Interp)}
$$

$$
\dfrac{\text{no pattern matches a non-empty prefix of } s \qquad s = w\,s' \qquad w = \mathit{err}(s) \qquad s' \Rightarrow \bar\tau}
      {s \Rightarrow \mathsf{ERROR}\;\bar\tau}
\;\textsf{(L-Error)}
$$

Here *White* is `white+`, *Comment* is the pattern of §2.3.2, `tok_P(w)`
is the token of class *P* with text *w* (and, for a literal, the value
decoded from it, §2.8–§2.9), and `holed(s)` holds when *s* starts with a
string literal that has a hole (§2.10.1). `err(s)` is a non-empty prefix of
*s* made of whole characters; beyond that its extent is unspecified (both
implementations make it as long as the prefix the lexer's automaton read
before it failed). An `ERROR` token always comes with a diagnostic (§2.13);
lexing goes on after it, so that every lexical error of a file is reported.

In L-Skip, white space and a comment are each matched against the token
patterns too: a comment wins against an operator of the same length
(§2.3.2), and white space matches no other pattern.

**2.2.3 The `NEWLINE` token.** A line end (§2.1.2) is the token `NEWLINE`.
CR LF is matched as one token because the longest match takes both
characters.

$$
\dfrac{w \in \{\texttt{CR LF}, \texttt{LF}, \texttt{CR}, \texttt{FF}\} \text{ is the longest match at } s}{\mathsf{tok}(w) = \texttt{NEWLINE}}
\;\textsf{(L-Newline)}
$$

**2.2.4 No separator is needed.** Two tokens need no white space between
them unless the longest match would join them: `123abc` is `123` and
`abc`, `f(x)` is `f`, `(`, `x`, `)`, while `a+-1` is `a`, `+-`, `1`
(`+-` is one operator) and `x'y` is the one name `x'y`.

**2.2.5 Agreement.** IdyllBoot's lexer (`IdyllBoot/src/Lex.idl`) runs an
automaton generated by Scythe from `IdyllBoot/lex/Token.scythe`, which
declares the Rust lexer's patterns in priority order; the generator's
`@strict` mode refuses the declaration if declaration order and the Rust
lexer's priorities would choose differently anywhere. The string-with-holes
procedure of §2.10.2 is ported line for line. The two lexers are compared
token for token on every program of the test corpora
(`compiler/idyllic/tests/boot.rs`, `boot_lexes_and_lays_out_as_this_compiler_does`).
IdyllBoot counts lexical errors rather than reporting each with a message;
which programs are refused is the same.

## 2.3 White space and comments

**2.3.1 White space.** A run of `white` characters (§2.1.5) separates
tokens and is otherwise ignored (L-Skip). A line end is not white space: it
is a `NEWLINE` token (§2.2.3).

$$
\dfrac{w \in \texttt{white}^{+}}{w \in \mathit{White}}
\;\textsf{(L-White)}
$$

**2.3.2 Line comments.** A comment starts with two hyphens and runs to the
end of its line, the line end not included:

```
comment ::= '-' '-' linechar*
```

$$
\dfrac{w = \texttt{--}\,v \qquad v \in \texttt{linechar}^{*}}{w \in \mathit{Comment}}
\;\textsf{(L-Comment)}
$$

A comment is matched wherever a token may start. Because it runs to the
end of the line, it is always at least as long as any operator that starts
at the same place, and it wins a tie (priority, §2.12). So **an operator
cannot begin with `--`**: `-->` and `--|` begin comments. `--` after the
first character of an operator is part of the operator: `|--` and `<--`
are operators (`OP`), and `x |-- y` applies one.

**Note.** This differs from Haskell, where `-->` is an operator and only a
run of dashes not followed by a symbol starts a comment.

A comment may hold any character but a line end and the characters of
§2.1.4.

**2.3.3 No block comments.** There are no block or nested comments. `{-`
is the token `{` followed by the operator `-`.

**2.3.4 Doc comments.** A **doc comment** is not a token and has no
lexical form of its own: it is the run of line comments directly above a
declaration, as chapter 4 and the tools read it. (**Informative.**) The
tools (the editor's hover, the REPL's finder) take the comment lines
immediately above a declaration's first line, stopping at a line that is
not a comment, strip `--` and one following space from each, and read the
result as Markdown. TUTORIAL ("Doc comments") adds that attributes and a
signature may stand between the comment and the equation, that a blank
line ends the run, and that a file's first comment followed by a blank
line describes the module. The compiler ignores doc comments.

## 2.4 Names

**2.4.1 Unqualified names.** A name starts with a letter or `_` and goes
on with letters, digits, `_` and `'`:

```
LOWER_IDENT ::= (lower | '_') idchar*      -- not a reserved word (§2.5.1), not '_'
UPPER_IDENT ::= upper idchar*              -- not 'Type'
```

$$
\dfrac{w \in (\texttt{lower} \mid \texttt{\_})\,\texttt{idchar}^{*} \qquad w \notin \mathit{Reserved} \cup \{\texttt{\_}\}}{w \in \mathcal{L}(\texttt{LOWER\_IDENT})}
\;\textsf{(L-Lower)}
\qquad
\dfrac{w \in \texttt{upper}\,\texttt{idchar}^{*} \qquad w \neq \texttt{Type}}{w \in \mathcal{L}(\texttt{UPPER\_IDENT})}
\;\textsf{(L-Upper)}
$$

The side conditions are the priority rule of §2.2.2: a reserved word
matches both its own pattern and `LOWER_IDENT`, and the reserved word, of
higher priority, wins; a longer name wins on length (`letter`, `inner`,
`Types`, `_x`). Names are ASCII only: `λ` or `é` in a name is an
unexpected character (§2.13). A prime goes on a name wherever it stands
after one: `x'`, `x''` and even `f'a'` are each one name, so a character
literal right after a name must be separated from it by a space (`f 'a'`).
`__` and `_1` are names; `_` alone is the punctuation token `_` (§2.6.3).

Upper and lower case decide what a name may be (§4, §5): binders and
variables are lower-case, constructors, types and modules upper-case.

**2.4.2 Qualified names.** A path of upper-case segments joined by dots,
written with no space, is one token:

```
upper_seg  ::= upper idchar*
QUAL_UPPER ::= upper_seg ( '.' upper_seg )+
QUAL_LOWER ::= upper_seg ( '.' upper_seg )* '.' (lower | '_') idchar*
```

$$
\dfrac{w \in \mathcal{L}(\texttt{QUAL\_UPPER}) \cup \mathcal{L}(\texttt{QUAL\_LOWER})}{\mathsf{tok}(w) \text{ is one token, its text } w}
\;\textsf{(L-Qual)}
$$

So `Nat.Z`, `App.Syntax.Expr` are `QUAL_UPPER`, and `M.double`,
`Std.Num.Int.max`, `Nat.Z.y`, `A._x` are `QUAL_LOWER`. The last segment of
a `QUAL_LOWER` may be a reserved word's spelling (`M.in` is one token). A
qualified name is a token so that `Nat.Z` is never read as `Nat` and a dot
pattern `.Z` (§4). A lower-case name followed by a dot is not qualified:
`r.x` is `r`, `.`, `x`, and `xs.D` is `xs`, `.`, `D` (a field or a
destructor, §4). Only the first segment of a qualified name can start a
token: `Foo.bar.baz` is `QUAL_LOWER` `Foo.bar`, `.`, `baz`.

## 2.5 Keywords

**2.5.1 Reserved words.** These words are tokens of their own and are
never names:

```
module   mod     use      data     codata   effect   Type
where    let     in       case     cocase   of       handle
with     if      then     else     and      or       inf
```

and the sign `∞` (U+221E), which is the same token as `inf` (§2.7.5).
`mod` is reserved and has no use: a program with `mod` outside a comment
or a literal is refused by the parser (§4.1.3). *Reserved* in L-Lower is
this set. `Type` is the only upper-case one.

**2.5.2 Contextual keywords `of` and `handle`.** `of` and `handle` are
lexed as reserved words, but the layout rule turns each one that does no
keyword's work back into the name `of` or `handle` (`LOWER_IDENT`): `of`
before layout (§3.2.1, Lay-Of), `handle` after it (§3.6, Lay-Handle). So a
function may be called `handle` and a field `of`. `with` stays a keyword
everywhere.

**2.5.3 Soft keywords.** These words are lexed as `LOWER_IDENT` and are
keywords only where the grammar looks for them (§4.1.4):

```
record   trait    instance   macro    infixl   infixr   infix
as       auto     return     impossible
```

Everywhere else each is an ordinary name. So are the words read after `@`
in an attribute (`pub`, `pkg`, `super`, `cfg`, `derive`, …, §4.3).

**2.5.4 Not keywords.** `otherwise` is a value of the prelude (§5),
`True` and `False` are `UPPER_IDENT`s the grammar reads as literals (§4),
and `type`, `do`, `forall`, `class` and `then`-like words of other
languages are ordinary names.

## 2.6 Operators and punctuation

**2.6.1 Operators.** An operator is a run of operator characters:

```
CON_OP ::= ':' opchar+
OP     ::= opchar+        -- not a reserved operator (§2.6.2), not starting with '--'
```

$$
\dfrac{w \in \texttt{opchar}^{+} \qquad w \notin \mathit{ReservedOp} \qquad w \text{ does not begin with } \texttt{:}\ \text{or}\ \texttt{--}}{w \in \mathcal{L}(\texttt{OP})}
\;\textsf{(L-Op)}
\qquad
\dfrac{w \in \texttt{:}\,\texttt{opchar}^{+}}{w \in \mathcal{L}(\texttt{CON\_OP})}
\;\textsf{(L-ConOp)}
$$

An operator starting with `:` is a **constructor operator** (`CON_OP`):
`::`, `:+:`, `:?`. (In the patterns of the Rust lexer `OP` also matches a
run starting with `:`; `CON_OP` has the higher priority and so wins every
such tie, which is what the side condition of L-Op says.) `#`, `,`, `;`,
`` ` ``, `"`, `'`, `_` and the brackets are not operator characters, so
they end an operator: `<#>` is `<`, `#`, `>`.

The longest match makes `->>` one operator, `==` one operator, `\>` one
operator, and `x!=y` the three tokens `x`, `!=`, `y`. Operators with
special meaning to the grammar but no token of their own are `OP`s or
`CON_OP`s with that text: `..` (a range), `...` (a view's patterns), `|>`,
`::`, `:?` (§4.1.2).

**2.6.2 Reserved operators.** These spellings are made of operator
characters but are punctuation tokens, not operators (*ReservedOp*):

```
!    \    :    .    =    <-    ->    =>    |    @
```

Each wins its tie with `OP` by priority, and loses to a longer operator on
length: `|` is punctuation and `||` an operator, `=` punctuation and `==`
an operator, `.` punctuation and `..` an operator, `@` punctuation and
`@@` an operator. `<-` is a token no rule of the grammar uses (§4.1.3).

**2.6.3 Other punctuation.** These tokens are not made of operator
characters:

```
(    )    {    }    [    ]    #    ;    ,    _
```

`_` is a token of its own (a wildcard or a hole, §4) and wins its tie with
`LOWER_IDENT`; `_x` is a name.

## 2.7 Special tokens

**2.7.1 `#[`.** A sequence or array literal opens with `#` and `[`: two
tokens. `#` is not an operator character, so it is always a token by
itself. The layout rule treats a `#` directly followed by `[` in the token
stream as opening a sequence literal (§3.4, Lay-Seq), and the grammar reads
`'#' '['` (§4). White space between them is allowed (the formatter writes
them together); with a line end between them the `[` is an ordinary
bracket to the layout rule, which suspends layout inside it all the same
(Lay-Bracket).

**2.7.2 `@`.** `@` is the punctuation token of §2.6.2. The grammar uses it
for attributes (`@pub`, `@derive(Show)`: `@` then a `LOWER_IDENT`, §4.3),
for an auto argument (`f @{x}`), and for an as-pattern (`x@p`). Since `@`
is an operator character, it joins an operator written against it: `x@-1`
is `x`, `@-`, `1`.

**2.7.3 `!`.** `!` is punctuation: it separates a type from its effect row
(`Int ! Div`, §4) and marks a macro call. A macro call is a `LOWER_IDENT`
or `QUAL_LOWER` with a `!` written directly after it, with no space, then
`(`, `[` or `{` (§13); macro expansion finds calls in the laid-out token
stream. `!=` and `!!` are operators.

**2.7.4 Backticks.** A name in backticks is one token, used as an
operator between its arguments:

```
BACKTICK ::= '`' bt_seg ( '.' bt_seg )* '`'
bt_seg   ::= (letter | '_') idchar*
```

$$
\dfrac{w = \texttt{`}\,v\,\texttt{`} \qquad v \in \texttt{bt\_seg}\,(\texttt{.}\,\texttt{bt\_seg})^{*}}{\mathsf{tok}(w) = \texttt{BACKTICK}(v)}
\;\textsf{(L-Backtick)}
$$

The token's text is *v*, without the backticks. No white space may stand
inside the backticks; a backtick that does not begin such a token is an
unexpected character.

**2.7.5 The infinite grade.** `∞` (U+221E) and `inf` are the same token,
`'∞'`, the grade "any number of times" (§8). `inf` is therefore not a name.

**2.7.6 Goals.** A named hole is one token:

```
GOAL ::= '?' (lower | '_') idchar*
```

The token's text is the name, without the `?`. A `?` not followed by a
lower-case letter or `_` is the operator `?` (or part of a longer
operator: `??x` is `??`, `x`). Note that `a?b` is `a` and the goal `?b`.

## 2.8 Numbers

**2.8.1 Integer literals.**

```
INT ::= '0' 'b' binit+
      | '0' 'o' octit+
      | '0' 'x' hexit+
      | nonzero digit*
      | '0'
```

$$
\dfrac{w \in \mathcal{L}(\texttt{INT})}{\mathsf{tok}(w) = \texttt{INT}(\mathit{val}(w))}
\;\textsf{(L-Int)}
$$

where `val(0b d…)`, `val(0o d…)`, `val(0x d…)` read the digits in base 2,
8, 16 (hexadecimal digits in either case) and `val(d…)` in base 10. The
value is an integer of any size: whether it fits is decided later
(§2.8.2). The radix prefixes are lower-case only (`0X1F` is `0` and the
name `X1F`). There is no digit separator (`1_000` is `1` and the name
`_000`) and no suffix (`1u8` is `1` and the name `u8`).

A decimal literal other than `0` does not start with `0`, so the longest
match stops after a leading zero: `007` is the three literals `0`, `0`, `7`
**[D-2.2]**, and `0x` with no digit after it is `0` and the name `x`.

**2.8.2 The range of an integer literal.** The lexer reads an integer of
any size. After negative literals are formed (§2.8.4), an `INT` whose value
lies outside −2⁶³ … 2⁶³ − 1 must be refused, with a parse error ("does not
fit in an Int, which is 64 bits"). So `9223372036854775808` is refused and
`-9223372036854775808` (and `-0x8000000000000000`) is the smallest `Int`.

A literal has no type of its own: it is read at the type wanted, `Int` by
default, or a sized integer type (`Int8` … `UInt64`), where it must fit
that type's range (§7, §11). Because the check above comes first, an
unsigned 64-bit value above 2⁶³ − 1 cannot be written as a literal at all,
even where a `UInt64` is wanted **[D-2.3]**.

**2.8.3 Float literals.**

```
FLOAT ::= digit+ '.' digit+
```

$$
\dfrac{w \in \mathcal{L}(\texttt{FLOAT})}{\mathsf{tok}(w) = \texttt{FLOAT}(\mathit{nearest}(w))}
\;\textsf{(L-Float)}
$$

A float literal has digits on both sides of its point: `1.5`, `0.25`,
`003.0`. `1.` is `1` and `.`; `.5` is `.` and `5`; `0..1` is `0`, `..`,
`1` (a range). There is no exponent (`1.5e3` is `1.5` and the name `e3`),
no hexadecimal float, and no spelling of infinity or NaN (`inf` is the
grade, §2.7.5). `nearest(w)` is the IEEE-754 binary64 value nearest the
decimal number *w*, ties to even. A literal too large for binary64 reads
as +∞ in the Rust lexer, which no runtime can then represent **[D-2.4]**.
A float literal is read at `Float` by default, or at `Float32` where one
is wanted (§7, §11).

**2.8.4 Negative literals.** A `-` written directly before a number, and
not directly after an operand, is the number's sign. This is a rewriting of
the token sequence, applied after layout and macro expansion (§3.1, §4.1.1),
and stated here because it decides what a literal is.

Let a token sequence be read with the virtual tokens and `NEWLINE`s
skipped (they are kept, in place, but are never one of the τ below). Call
**operand ends** the tokens `UPPER_IDENT`, `QUAL_UPPER`, `QUAL_LOWER`,
`LOWER_IDENT`, `GOAL`, `INT`, `FLOAT`, `STRING`, `CHAR`, `INTERP_END`,
`)`, `}`, `]`, `_`, `∞` and `Type`. Write `end(τ)` and `start(τ)` for the
byte offsets of a token's span.

$$
\dfrac{\tau_0 = \texttt{OP}(\texttt{-}) \qquad \tau_1 \in \{\texttt{INT}(n), \texttt{FLOAT}(x)\} \qquad \mathit{end}(\tau_0) = \mathit{start}(\tau_1) \qquad \neg\big(\mathit{end}(\tau_{-1}) = \mathit{start}(\tau_0) \wedge \tau_{-1} \text{ is an operand end}\big)}
      {\tau_{-1}\;\tau_0\;\tau_1 \;\leadsto\; \tau_{-1}\;\texttt{INT}(-n) \text{ or } \texttt{FLOAT}(-x)}
\;\textsf{(L-Neg)}
$$

The rule is applied from left to right, and τ₋₁ is the token before τ₀ in
the sequence *as already rewritten* (or none, at the start, when the second
conjunct is false). The new token's span runs from the `-` to the end of
the number. `−x` for a float flips its sign bit, so `-0.0` is negative
zero; `−n` for an integer is exact, before the range check of §2.8.2.

So `-1`, `f -1` (which is `f (-1)`), `(-1)`, `#[1, -2]`, `x - -1` and the
pattern `-1` hold the number −1, and `x - 1`, `x-1`, `f x-1` and the
section `(- 1)` subtract. `-` is the only operator so treated: `+-1` is the
operator `+-` and `1`, and there is no prefix `-` before anything but a
number literal (`0 - x` negates `x`).

## 2.9 Characters and strings

**2.9.1 String literals.**

```
strchar  ::= linechar - ('"' | '\')
STRING   ::= '"' ( strchar | '\' linechar )* '"'
```

A string literal is one line: it cannot hold a line end, and there are no
multi-line or raw strings. A backslash always pairs with the character
after it, so `\"` never ends the literal; the pair is then decoded as an
escape (§2.9.3). The token's value is `dec(v)` (§2.9.3), *v* the text
between the quotes; its type is `String` (§7). A string holds any
character but a line end and those of §2.1.4, a raw tab included.

A `"` that begins no `STRING` (no closing quote on its line) begins an
unterminated string: the text to the end of the line is one `ERROR` token
(§2.13).

**2.9.2 Character literals.**

```
charchar ::= linechar - ("'" | '\')
CHAR     ::= "'" ( charchar
                 | '\' linechar
                 | '\' ('x' | 'u' | 'U') (hexit | '{' | '}')+ ) "'"
```

$$
\dfrac{w = \texttt{'}\,v\,\texttt{'} \in \mathcal{L}(\texttt{CHAR}) \qquad \mathit{dec}(v) = c \text{, one scalar value}}{\mathsf{tok}(w) = \texttt{CHAR}(c)}
\;\textsf{(L-Char)}
$$

A character literal is one character or one escape; an escape with digits
is matched as far as its hexadecimal digits and braces go, and the result
is checked when decoded. The decoded text must be exactly one Unicode
scalar value: `'\x41BC'` matches the pattern and is refused for holding
three. Its type is `Char` (§7), one scalar value, not one byte.

`''` is an empty character literal, and `'` followed by a character (or an
escape) and no closing quote is an unterminated one: each is an `ERROR`
token (§2.13). So `'ab'` is the unterminated `'a` followed by the name
`b'`, and is refused.

**2.9.3 Escapes.** The same escapes are read in strings, in characters and
in the pieces of a string with holes. `dec` maps the text between the
quotes to the scalar values it stands for:

| Escape | Stands for |
| --- | --- |
| `\n` `\r` `\t` | U+000A, U+000D, U+0009 |
| `\0` `\a` `\b` `\f` `\v` | U+0000, U+0007, U+0008, U+000C, U+000B |
| `\\` `\'` `\"` | `\`, `'`, `"` |
| `\$` | `$` (so that `\${` is not a hole, §2.10) |
| `\x` *hh* | the code point *hh*: exactly 2 hexadecimal digits (U+0000–U+00FF) |
| `\u` *hhhh* | exactly 4 hexadecimal digits |
| `\u{` *h…* `}` | 1 to 6 hexadecimal digits, closed by `}` |
| `\U` *hhhhhhhh* | exactly 8 hexadecimal digits |

$$
\dfrac{}{\mathit{dec}(\varepsilon) = \varepsilon}\;\textsf{(L-Escape-End)}
\qquad
\dfrac{c \neq \texttt{\textbackslash}}{\mathit{dec}(c\,v) = c\;\mathit{dec}(v)}\;\textsf{(L-Escape-Char)}
\qquad
\dfrac{e \in \{\texttt{n},\texttt{r},\texttt{t},\texttt{0},\texttt{a},\texttt{b},\texttt{f},\texttt{v},\texttt{\textbackslash},\texttt{'},\texttt{"},\texttt{\$}\}}{\mathit{dec}(\texttt{\textbackslash}\,e\,v) = \sigma(e)\;\mathit{dec}(v)}\;\textsf{(L-Escape)}
$$

$$
\dfrac{(p, k) \in \{(\texttt{x},2), (\texttt{U},8)\} \cup \{(\texttt{u},4) \mid v_1 \neq \texttt{\{}\} \qquad h = h_1\cdots h_k \in \texttt{hexit}^{k} \qquad \mathit{scalar}(h)}
      {\mathit{dec}(\texttt{\textbackslash}\,p\,h\,v) = \mathrm{chr}(h)\;\mathit{dec}(v)}
\;\textsf{(L-Escape-Hex)}
$$

$$
\dfrac{h \in \texttt{hexit}^{k} \qquad 1 \le k \le 6 \qquad \mathit{scalar}(h)}
      {\mathit{dec}(\texttt{\textbackslash u\{}\,h\,\texttt{\}}\,v) = \mathrm{chr}(h)\;\mathit{dec}(v)}
\;\textsf{(L-Escape-Braced)}
$$

σ is the table above; *v₁* is the character after `\u`; `chr(h)` is the
character whose code point the digits *h* give in base 16, and
`scalar(h)` holds when that code point is a Unicode scalar value
(U+0000–U+D7FF or U+E000–U+10FFFF). An escape with digits takes exactly as
many as it says and no more, so the text after it is never read as part of
it: `"\u00e9a"` is `éa` and `"\x41BC"` is `ABC`.

Anything else after a backslash is an error (§2.13): an unknown escape
(`\q`), too few digits (`\x4`, `\u00e`), a braced escape with no digit,
more than six, or no closing brace, a value that is no scalar value
(`\u{D800}`, `\u{110000}`, `\UFFFFFFFF`), and a backslash at the very end
of the text.

**Note.** For recovery the Rust lexer decodes an unknown escape as the
character after the backslash, and a malformed escape with digits as
U+FFFD, so that later passes can go on; the program is refused all the
same.

## 2.10 Strings with holes

**2.10.1 Holes.** A string literal may have **holes**: `${e}` puts the
value of the expression *e* into the string, written as its type's
`Display` instance says, and `${e:?}` as its `Debug` instance says (§11).
A string literal *has a hole* when, read from its opening quote under the
procedure of §2.10.2, a `$` not escaped by a backslash is followed by `{`.
A literal without a hole is a `STRING` (§2.9.1); `"\${x}"` is the string
`${x}`, and a `$` not followed by `{` is an ordinary character (`"$5"`).

A string with holes is not one token but a sequence of them:

```
interp_string ::= INTERP_START hole_tokens ( INTERP_MID hole_tokens )* INTERP_END
```

where `INTERP_START` holds the text from the opening quote to the first
`${`, each `INTERP_MID` the text between a hole's `}` and the next `${`,
and `INTERP_END` the text from the last hole's `}` to the closing quote,
each decoded by `dec` (§2.9.3) and possibly empty; `hole_tokens` are the
tokens of the hole's text, lexed by §2.2 as a text of its own. The spans of
the pieces cover their delimiters: `INTERP_START` the opening quote and
the `${`, `INTERP_MID` the `}` and the `${`, `INTERP_END` the `}` and the
closing quote. The grammar reads a hole's tokens as an expression,
optionally followed by the `CON_OP` `:?` (§4).

**2.10.2 Reading a string with holes.** When the lexer's longest match at
a position begins with `"` (a `STRING`, or an unterminated string), the
string is read again by hand from its opening quote, byte by byte:

1. **The string.** From the byte after the quote: a `"` closes the string;
   a line end (LF, CR or FF) or the end of the text ends it unclosed; a
   `\` skips itself and the whole character after it; `$` followed by `{`
   opens a hole, whose text starts after the `{` and ends at the `}`
   found by step 2, and reading goes on after that `}`; any other
   character is skipped. If no hole was found, the procedure gives
   nothing, and the token of the longest match stands (L-Token).
2. **A hole's end.** From the start of the hole's text, with a depth of
   0: `{` increases the depth; `}` at depth 0 ends the hole, and at depth
   *d* > 0 decreases it; `"` starts a string, which is skipped to its end
   by step 3; `'` not directly after a letter, digit or `_` (so not a
   prime of a name, as in `xs'`) starts a character literal, which is
   skipped if one closes there (one character, one escape, or an escape
   with digits as far as its digits and braces go, then `'`), and is
   otherwise an ordinary character; LF, CR and the end of the text end the
   hole unclosed; any other byte is skipped.
3. **A string inside a hole.** From the byte after its quote: `"` ends
   it; LF or CR, or the end of the text, leaves it unclosed (and so the
   hole); `\` skips itself and the next byte; `${` skips a hole of its own
   by step 2.

Then the pieces and the holes become the tokens of §2.10.1, each hole's
text lexed on its own (L-Interp). Because a hole is lexed as any text is,
it may hold any expression: a string with holes of its own, braces, a
character literal `'}'`.

**2.10.3 Errors.** A hole whose text is empty or only white space is an
error (`"${}"`; write `\${` for the characters themselves). A string never
closed, or a hole never closed, is an error. A hole cannot span a line end
(steps 2 and 3), so a hole broken across two lines leaves its string
unterminated. (For recovery, the Rust lexer makes an unclosed hole run to
the end of the file and lexes all of it as the hole's text; this is
unspecified.)

**Note.** Step 2 ends a hole only at LF or CR, not at a form feed, while
step 1 ends the string at a form feed. A form feed inside a hole is
therefore lexed as a `NEWLINE` token in the middle of the string, which
the layout rule then sees **[D-2.6]**.

## 2.11 Literate modules

**2.11.1 What is read.** A file named `Name.lidl` is a **literate module**:
a CommonMark document whose fenced code blocks of the kind `idyll` are the
module's code. It is the module `Name` exactly as `Name.idl` would be
(§5). The reader turns the file's text into a module text of the same
length, which is then lexed by §2.2 as the text of any `.idl` file is.

$$
\dfrac{\mathit{code}(s) \Rightarrow_{\mathrm{file}} \bar\tau}{s \Rightarrow_{\mathrm{lidl}} \bar\tau}
\;\textsf{(L-Literate)}
$$

**2.11.2 Lines and fences.** The file is split into lines at LF; a CR
before the LF is not part of the line **[D-2.5]**. A line **opens a fence**
when it has at most three spaces, then three or more backticks or three or
more tildes, then an info string (the rest of the line, trimmed), which
for a backtick fence holds no backtick. A fence is **closed** by the first
later line with at most three spaces, at least as many of the same
character, and nothing after but spaces; a fence never closed runs to the
end of the file. A line that opens a fence with more than three spaces of
indentation is prose (or an indented code block), unless its info string's
first word is `idyll`.

If the first line of the file is `+++` (after an optional BOM, trailing
spaces ignored), the file opens with **front matter**, TOML up to the next
`+++` line (or the end of the file, an error); fences are looked for only
after it. Its keys are `title` and `defer`; others draw a warning, and a
`[dependencies]` table is an error.

**2.11.3 Cells.** A fence whose info string's first whitespace-separated
word is exactly `idyll` is a **cell**, whose kind is given by its second
word:

| Info string | Kind | In the module's code |
| --- | --- | --- |
| `idyll` | code | yes |
| `idyll eval` | run | no (an entry run against the module, §15) |
| `idyll skip` | sketch | no |
| `idyll` *other* | (an error; read as a sketch) | no |

After the kind a cell may carry `key=value` attributes: `id=name` (a
letter, then letters, digits, `-` and `_`; two cells of one `id` are an
error) and `timeout=` a length (`500ms`, `60s`, `2m`). Any other word is an
error. A fence of any other info string, and everything inside it, is
prose; so is an `output` block. A cell must start at column 0: a cell
fence indented by one to three spaces is an error (and its body is not
code), so that the module's columns are the file's.

**2.11.4 The module text.** `code(s)` is *s* with every byte that is not in
the **body** of a code cell (the lines strictly between its fences) replaced
by a space, except LF and CR, which are kept. Byte offsets, lines and
columns in `code(s)` are therefore those of the file (§2.1.3), and a
diagnostic needs no mapping. A character of several bytes outside a cell
becomes as many spaces; a BOM at the start of the file is outside every
cell and becomes three spaces.

**Note.** IdyllBoot does not read literate modules **[D-2.5]**.

## 2.12 Token classes

The tokens of a module, and the patterns the lexer matches them by. The
priority decides ties of length (§2.2.2): a higher number wins. Classes of
priority "—" never tie with another.

| Class | Pattern | Examples | Priority | Rust (`token.rs`) | IdyllBoot (`Token.scythe`) |
| --- | --- | --- | --- | --- | --- |
| (skipped) white space | `white+` | | — | `#[logos(skip)]` | `@skip` |
| (skipped) comment | `'--' linechar*` | `-- note` | 2 | `#[logos(skip)]` | `Comment` |
| `NEWLINE` | `newline` | | — | `Newline` | `Newline` |
| reserved word | §2.5.1 | `let`, `Type`, `inf`, `∞` | 2 | `Let`, `Type`, `Infinity`, … | `Let`, … |
| punctuation | §2.6.2, §2.6.3 | `->`, `\|`, `(`, `_`, `#` | 2 | `RArrow`, `Bar`, … | `RArrow`, … |
| `UPPER_IDENT` | §2.4.1 | `Nat`, `Just'` | 1 | `UpperIdent` | `Upper` |
| `LOWER_IDENT` | §2.4.1 | `x`, `_go`, `x'` | 1 | `LowerIdent` | `Lower` |
| `QUAL_UPPER` | §2.4.2 | `Nat.Z` | — | `QualUpper` | `QualUpper` |
| `QUAL_LOWER` | §2.4.2 | `M.double` | — | `QualLower` | `QualLower` |
| `OP` | §2.6.1 | `+`, `==`, `\|>`, `..` | 1 | `OpIdent` | `Op` |
| `CON_OP` | §2.6.1 | `::`, `:?` | 3 | `ConOpIdent` | `ConOp` |
| `BACKTICK` | §2.7.4 | `` `div` `` | — | `BacktickIdent` | `Backtick` |
| `GOAL` | §2.7.6 | `?todo` | — | `Goal` | `Goal` |
| `INT` | §2.8.1 | `42`, `0xFF` | — | `Int` | `Bin`, `Oct`, `Hex`, `Dec` |
| `FLOAT` | §2.8.3 | `1.5` | — | `Float` | `Float` |
| `STRING` | §2.9.1 | `"a\n"` | — | `Str` | `Str` |
| `CHAR` | §2.9.2 | `'a'`, `'\u{7d}'` | — | `Char` | `Char` |
| `INTERP_START`, `INTERP_MID`, `INTERP_END` | §2.10 | `"a ${` … `} b"` | (by hand) | `InterpStart`, … | (by hand, `Lex.pieces`) |
| `ERROR` | §2.13 | | — | `Error` | `UnclosedString`, `UnclosedChar`, `Quote`, `EmptyChar` |
| `⟨{⟩` `⟨;⟩` `⟨}⟩` | inserted by §3 | | — | `VLBrace`, `VSemi`, `VRBrace` | `VLBrace`, … |

The `ERROR` patterns that recognise malformed literals are:

```
unclosed_string ::= '"' ( strchar | '\' linechar )*
unclosed_char   ::= "'" ( charchar | '\' linechar | '\' ('x'|'u'|'U') (hexit|'{'|'}')+ )
quote           ::= "'"
empty_char      ::= "'" "'"
```

Each is shorter than the well-formed literal it is a prefix of, so it is
taken only when the literal does not close. (In the Rust lexer priorities
are logos's: the explicit `priority = 1` on the three generic patterns
and `priority = 3` on `CON_OP`, the computed priority of each fixed token,
which is at least 2, and that of the comment. Only the order between
classes that can tie matters; the table's numbers record it.)

## 2.13 Lexical errors

A conforming implementation must refuse a module whose text has any of
the following, and should report each at the bytes it concerns. The
messages are the Rust compiler's; IdyllBoot counts the same errors without
messages (§2.2.5). An `ERROR` token stands where the error is, and lexing
goes on (L-Error).

| Error | Where | Message (Rust) |
| --- | --- | --- |
| a file that is not UTF-8 | before lexing | "stream did not contain valid UTF-8" |
| a character no pattern matches (a non-ASCII letter, a stray `` ` ``, a U+FEFF not at the start, a direction control outside a comment or literal) | the character | "unexpected character '…'" |
| a direction control (§2.1.4) in a comment, string or character | the character | "a character that changes the direction text is shown in, U+…" |
| an unterminated string | the string to the end of its line | "unterminated string literal" |
| an unterminated character, or a lone `'` | the literal | "unterminated character literal" |
| `''` | the literal | "empty character literal" |
| a character literal decoding to more than one scalar value | the literal | "character literal contains more than one codepoint" |
| an unknown escape | the escape | "unknown escape sequence '\…'" |
| `\x`, `\u`, `\U` with too few digits | the escape | "'\x' escape needs exactly 2 hexadecimal digits", … |
| `\u{}`, more than six digits, no `}` | the escape | "'\u{}' escape needs at least one hexadecimal digit", … |
| an escape that is no scalar value | the escape | "invalid Unicode scalar value U+…" |
| a backslash at the end of a literal's text | the backslash | "trailing backslash in literal" |
| an empty hole | the hole | "`${}` needs an expression inside" |
| a hole never closed | the hole | "this `${` is never closed" |

Errors that are not lexical but concern literals: an integer literal out of
range (§2.8.2) is a parse error; a literal that does not fit the sized type
it is read at is a type error (§7). The errors of a literate file's
Markdown (§2.11) are reported with the file's other errors.

## Sources

- `compiler/idyllic-lexer/src/token.rs` (the patterns, priorities and
  token vocabulary), `src/lib.rs` (`tokenize`, the BOM, direction
  controls, `interpolated`, `hole_end`, `char_body`, `string_end`,
  `pieces`, the literal callbacks and `resolve_escapes`), `src/keyword.rs`
  (`RESERVED`, `Soft`), `tests/lexer.rs`.
- `compiler/idyllic-span/src/lib.rs` (`line_ends`, `LineIndex`: lines and
  byte columns, the BOM).
- `compiler/idyllic-parser/src/lib.rs` (`literal`: the 64-bit check;
  `negative_literals`, `ends_operand`; the interpolation hole and `:?`).
- `compiler/idyllic/src/literate.rs` (`read`, `opening`, `closes`, `info`,
  `front_matter`), `compiler/idyllic/src/macros.rs` (`calls_in`: the
  touching `!`).
- `idyll-driver/src/lsp/features.rs` (`doc_comment`).
- `IdyllBoot/lex/Token.scythe`, `IdyllBoot/src/Lex.idl`,
  `IdyllBoot/src/LexMachine.idl` (generated), `IdyllBoot/src/Literal.idl`
  (escapes, integer range), `IdyllBoot/src/Parse.idl` (`negatives`,
  `endsOperand`).
- `compiler/idyllic/tests/boot.rs` (the differential lexing test).
- `TUTORIAL.md`: "Numbers", "Sized integers and floats", "Strings",
  "Characters", "Doc comments", "Literate modules and notebooks", "Syntax
  reference" (Names, Reserved words); `docs/LITERATE.md`; `docs/STYLE.md`.
- The fuzz audit (`audit/fuzz.md`, FZ-8) for BOM, line-end and
  direction-control handling, each re-checked against the current code.
