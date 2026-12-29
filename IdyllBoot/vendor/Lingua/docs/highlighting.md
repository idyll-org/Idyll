# Highlighting: one answer for the editor and the prompt

A Lingua language server colours a file with semantic tokens. The same answer
colours what is typed at a prompt. This guide covers how a token gets its
class, how a compiler refines that with what it knows, and how the two front
ends share it.

## Two steps

**1. By kind and spelling.** With a `tree` feature, every token of the lossless
tree is classified from the name the grammar gave its kind and from its text.
This needs nothing from the compiler.

**2. By what the compiler resolved.** With a `resolved` feature as well, the
compiler says what particular occurrences are, and those override step 1.

A spelling cannot say that a name is a function's. Name resolution can, and it
can say so of one occurrence and not another with the same spelling. This is
how Idyll's own language server colours a file, and the classes are its.

```idris
lsp! {
  pub Server "miniml" for Session
    | text = setSessionSource
    | tree = treeOf
    | resolved = resolvedOf
    …
}
```

## The classes

In the order the protocol indexes them:

`keyword`, `type`, `enumMember`, `function`, `variable`, `number`, `string`,
`operator`, `namespace`, `comment`

`Lingua.Lsp.classOf "function"` answers a class's index, or `-1` for a name that is not
one.

## Step 1: how a token is classified

From the kind's name and the token's text, first match wins:

| the kind's name contains…, or the text is…          | class      |
| --------------------------------------------------- | ---------- |
| `Whitespace` or `Error`, or the text is blank       | none       |
| `Comment`                                           | `comment`  |
| `Ident` or `Name`                                   | `variable` |
| `String` or `Str`                                   | `string`   |
| `Number`, `Int` or `Float`, or the text is all digits | `number` |
| the text is all letters and `_`                     | `keyword`  |
| anything else                                       | `operator` |

So the lexer's constructor names do the work: call an identifier token `Ident`
or `LowerIdent` and it is a `variable`; a token the grammar spells out as a
word, like `"let"`, is a `keyword`; one spelled in symbols is an `operator`.

Step 1 never produces `type`, `enumMember`, `function` or `namespace`. Those
come only from step 2.

## Step 2: `resolved`

```idris
resolved : db -> Int -> Vector (Int, String)
```

Each pair is the **byte a token starts at** and the class it resolved to:
`"function"`, `"type"`, `"enumMember"`, `"namespace"` or `"variable"`. A token
that starts at a listed byte takes that class; every other token keeps what
step 1 gave it. A class name that is not one of the ten is ignored.

`resolved` needs `tree`; a server with one and not the other is an error.

A language's reads the side table its name resolution pass filled (a
`Lingua.Table`). A binder whose kind is `function` is a function where it is
bound and at every use:

```idris
resolvedOf : SessionDb -> Int -> Vector (Int, String) ! ServerEffects
resolvedOf db file =
  let
    binders = bindersOf db file
  in if V.isEmpty binders then written (treeOf db file)
    else V.concatMap functionUses binders

functionUses : Binder -> Vector (Int, String)
functionUses b = if b.kind != "function" then V.empty
  else V.map (\(at : Span) -> (spanStart at, "function")) (V.pushFront b.uses b.at)
```

For `let f = fun x -> x in f 1`, both occurrences of `f` are `function` and
both of `x` are `variable`, though all four are the same kind of token.

### Text that does not resolve yet

At a prompt, most of what is on screen is unfinished. `let foo a = a` with no
`in` yet is not a program, name resolution has nothing to say, and every name
would fall back to `variable`.

The fix is in the compiler's `resolved`, not in Lingua: when nothing resolved,
answer from what is written. MiniML's `written` treats as a function's name:

- the name of a `let` with parameters after it, `let foo a = …`;
- the name of a `let` whose value is a `fun`, `let g = fun x -> …`;
- the name of a `let rec`, which has parameters;
- any use spelled the same as one of those.

No scope is known in this fallback, so a name that shadows another is not told
from it. That is corrected as soon as the entry is whole and resolves.

A language with other binding forms writes its own version of this; the shape
to copy is "resolved if there is anything resolved, otherwise by syntax".

## What the server writes

A server with a `tree` writes:

```idris
tokensServer : SessionDb -> Int -> Vector (Int, Int, Int) ! ServerEffects
```

Each triple is a coloured token's start byte, end byte and class index, in
order. With `resolved` it is `refined (classified display tree) resolved`;
without, just `classified display tree`.

This is what the server encodes for `textDocument/semanticTokens/full`, and it
is public so that other things can ask the same question.

## The prompt asks the same question

`repl!` looks for a server declared for its database. When there is one, what
is typed is set as file `0` and coloured by `tokensServer db 0`, shown through
the current [theme](repl.md#themes). When there is none, the prompt runs step 1
on the tree itself.

Requirements for the shared path:

- the `lsp!` has a `tree` feature;
- it is declared in the same package as the `repl!`, in any module and in
  any order: `repl!` waits for what `lsp!` leaves, or goes on without it once
  every call has run ([examples/Session](../examples/Session/src) has the
  server in `Server.idl` and the prompt in `Prompt.idl`);
- both name the same database after `for`.

Nothing is configured on the prompt's side. The link is a compile-time binding
`lsp!` leaves and `repl!` reads.

The prompt colours a line at a time, so a token that runs over several lines
does not colour the start of the next. `Lingua.Repl.painted theme text classes`
colours any text the same way, given a theme (`Lingua.Repl.themeNamed "soft"`)
and the classes that `tokensServer` answers.

## Formatting in the editor

The other feature added to `lsp!` alongside these is `format`:

```idris
format : db -> Int -> String
```

It answers the file's text set out, normally a `format!` formatter applied to
the file's tree. The server answers `textDocument/formatting` with a single
edit replacing the whole file, or with no edits when the text is already what
the formatter would write. See [format.md](format.md).
