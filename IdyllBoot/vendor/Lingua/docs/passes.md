# Passes: what is automatic, and the newer parts of `pass!`

[DESIGN.md §5](DESIGN.md#5-lang-and-pass) introduces `pass!`, contexts, `later`
and `raw`. This guide covers what a pass does without being told, and five
later additions: saying which sort a case is for, `node`, cases that answer
something other than a node, passes that start partway down a program, and
passes that fold a program into a value.

## What a pass does on its own

A pass is written as the cases that change something. Everything else is
generated, and it behaves much like a recursion scheme: you say what happens at
the productions you care about, and the traversal carries it through the rest
of the structure.

Specifically, for `pass! { lower : Surface -> Core … }`:

- **One function per sort**: `lowerExpr`, `lowerStmt`. Each takes a node of the
  source and answers the target's.
- **Children are translated first.** A field a case names arrives already
  translated, as a row of the target. A case for `Bin { lhs, rhs }` never calls
  the pass on `lhs` itself.
- **Unchanged productions are copied.** Any production the target kept as the
  source has it needs no case. Its node is written again with its children
  translated.
- **Provenance is kept.** A node a case writes is from where the node it replaces
  was; written to a tree, it covers the bytes the source node had, and
  takes the tokens the source had between its pieces, so
  the tree written is byte for byte the text read. A case never says so.

So a pass with a case only for a leaf reaches every such leaf however deep it
is:

```idris
pass! {
  deepen : Shapes -> Depths with depth : Int
    | Expr.Var { name } -> Var { name, depth }
    | Lam { param, later body } -> Lam { param, body = body (depth + 1) }
}
```

A context names its type (`with depth : Int`): Idyll's signatures name every
type, and the context is the first argument of every function the pass
writes.

`Pat.Var` and `Pat.Wild` have no case and are copied. `Lam` has a case only
because it changes the context for its body; without a context to change, the
`Var` case alone would be enough.

A case for a recursive production is needed when there is additional work at
that node: a context to extend (`later`), a child to inspect before translating
it (`raw`), or a different node to write. It is never needed just to keep the
traversal going.

What is **not** inferred: a production the target dropped or changed must have
a case. Leaving one out is an error at the pass, naming the production.

## Which production a case is for

A case names its production bare, and a node written in a body does too:

```idris
| Lam { param, body } -> Lam { param, body }
```

When two sorts each have a production of that name, say which with the sort,
as a constructor is said of its type:

```idris
| Expr.Var { name } -> Var { name, depth }
| Pat.Var { name }  -> Pat.Var { name }
```

The rules:

| written                   | means                                                                      |
| ------------------------- | -------------------------------------------------------------------------- |
| a case `Var { … }`        | the source's only `Var`; if two sorts have one, the case is for both (the original said which to choose; this port does not yet) |
| a case `Pat.Var { … }`    | `Pat`'s                                                                    |
| `Var { … }` in a body     | the `Var` of the sort being written, if it has one; otherwise the only one |
| `Pat.Var { … }` in a body | `Pat`'s                                                                    |

The flat names from [languages.md](languages.md) are never written inside a
pass.

## What a case has in scope

| name    | what it is                                                                   |
| ------- | ---------------------------------------------------------------------------- |
| fields  | each named field, already translated (or a function, `later`; or untranslated, `raw`) |
| `here`  | the `Lingua.Span.Span` of the node being rewritten: where a diagnostic about it points |
| (effects) | what the pass says after the target, `pass! { lowerCounting : Surface -> Core ! State Int … }`: a case may perform them |
| `node`  | the node itself as the source has it                                         |
| `src`   | the source's tables, to read a `raw` row with                                |
| `out`   | to a tree: the tree being read, for what else a case wants of it             |
| `kept`  | to a tree: `kept op` writes a token the case was given as it was, with what was around it |
| context | the name after `with`, if the pass has one                                   |

### `node`

`node` is the node the case is for: a `CalcNode` when the source is a tree of
`Calc`, a row when it is tables. Use it when a case needs more of the node than its fields.

```idris
pass! {
  pub onlyExprs : Calc -> Core from Expr
    | Bin { lhs, op, rhs } -> Prim { op, args = V.fromList #[lhs, rhs] }
    | Literal { number } -> Literal { number = number ++ "@" ++ S.fromInt (spanStart (spanCalc node)) }
}
```

(A string with holes, `"${number}@…"`, cannot be written in a case yet: it
reaches the macro as text with no place, and its holes are filled before
the pass's names are bound.)

`here`, `node` and, to a tree, `out` and `kept` are bound only in the cases whose body
mentions them.

`here` is still the right thing for a diagnostic; `node` is for everything else
the tree knows, such as a token the language dropped, or the node's parent.

## Cases that do not answer a node

What a case answers is its sort's function's answer. That is usually a node of
the target, but it can be anything every case of the sort agrees on. One
declaration may become several nodes, for the case above to put together:

```idris
pass! {
  pub spread : Calc -> Core from File
    | File _ -> (V.empty : Vector CoreExpr)
    | Stmt _ -> (V.empty : Vector CoreExpr)
    | File { stmts } -> V.concat stmts
    | Let { value } -> V.singleton value
    | ExprStmt { expr } -> V.fromList #[expr, expr]
    | Bin { lhs, op, rhs } -> Prim { op, args = V.fromList #[lhs, rhs] }
}
```

A sort that answers something other than a node says so with the
ascription in its otherwise case, `(V.empty : Vector CoreExpr)`: the pass's
functions have signatures, and that is where the type is read from.

Here `spreadStmt` answers a list of expressions and `spreadFile` concatenates
them.

**From a tree, such a sort also needs a fallback.** A lossless tree can hold a
node that is not what its rule says, because something is missing in it. For a
sort that answers nodes, the generated function answers "no node" for those.
For a sort that answers something else, there is no value Lingua could invent,
so the pass must say:

```idris
| Stmt _ -> (V.empty : Vector CoreExpr)
```

`| Sort _ -> expr` is what `passSort` answers for a malformed node of that
sort. Naming a sort the source does not have is an error at the case.

## A pass over part of a program: `from`

A pass need not be of a whole program. `from` lists the sorts it starts at:

```idris
pass! {
  lowerTy : Grouped -> Ast from Type, Row
    | Arrow { param, result } -> …
}
```

With a context, `from` follows it: `pass! { p : A -> B with env : Env from Type … }`.
In this port `from` is for a pass from a tree; from tables it is an error
saying so.

A rooted pass differs from a whole one in three ways:

- **It has a function for each listed sort and each sort reachable from
  them**, and none for the rest. `from Type, Row` gives `lowerTyType`,
  `lowerTyRow` and whatever those hold.
- **Only those sorts are checked.** A production elsewhere in the source that
  the target dropped does not need a case.
- **It has no entry point.** There is no `lowerTy program`. The caller calls
  the sort's function directly.

The functions take the context if there is one, and the node; the target
being written is the effect (`CoreWriting`), so a caller runs them under
`writtenCore`:

```idris
lowerTyType node                    -- no context
elaborateExpr env node              -- with one

p = writtenCore (\(u : ()) -> onlyExprsExpr e)    -- `e : CalcNode`, an expression
```

**What it is for.** A compiler written by hand is moved onto passes one part at
a time. The hand-written code calls the part that is already a pass, and the
pass grows a group of rules at a step. Without `from`, a pass must cover every
production the target changed before it compiles at all.

**Limits.**

- A sort in `from` must be one the source has.
- A pass that writes a **tree** cannot be rooted. It already has a function for
  every sort, so there is nothing for `from` to choose, and saying it is an
  error.

## A pass that folds: `fold`

Some passes don't write a language. They collect something from a program: the
names it mentions, the constants it uses, whether it calls anything. Written as
an ordinary pass, every production needs a case, so the pass is no shorter than
the `match` it replaces. `fold` gives the answer for nothing and a way to put
two answers together. Then a production with no case answers its children's
answers put together:

```idris
pass! {
  pub depthsOf : Calc -> Vector Int with depth : Int from Expr fold V.empty V.append
    | Literal {} -> V.singleton depth
    | Paren { later expr } -> expr (depth + 1)
}
```

- **After the arrow is the answer's type.** It documents what the pass
  answers, and nothing checks it.
- **`fold` takes two parts.** The first is a name, possibly qualified by
  modules (`V.empty`, `0`, `HashSet.empty`), a literal, or something in
  brackets. Everything after it, up to the first case, is the second part:
  `V.append`, `HashSet.union`, `(\(a : Bool) (b : Bool) -> a or b)`.
- **A production with no case** answers its children's answers combined from
  left to right, in field order, starting from the empty answer:
  `combine (combine empty first) second`. A list field adds each element in
  turn. An optional field adds its answer when it is present. A field that
  isn't a node, such as a name, a number or a token, adds nothing. Because the
  order is left to right, an answer that depends on order, like names in order
  of first appearance, comes out in source order.
- **A case** takes fields the same way any case does: already folded, `later`
  (a function from a context to the child's answer, for a binder), or `raw`.
  It may use `here`, `node` and `src`. There is no `out`, because a fold
  writes no target.
- **From a tree**, a node that doesn't match its rule answers the empty
  answer, unless the pass says otherwise with `| Stmt _ -> …`.

With `from`, a fold has a function for each sort it reaches and no entry point.
Each function takes the context if there is one, and the node:
`depthsOfExpr 0 e`. A whole fold's entry point is `freeIn bound program`, or
`referred root` for a tree.

A truth is a fold too:

```idris
pass! {
  pub calls : Calc -> Bool fold False (\(a : Bool) (b : Bool) -> a or b)
    | Call {} -> True
}
```

The tests in [the Calc example](../examples/Calc/src) (32, every expected
value the original's) cover both table and tree languages, a context with
`later`, `from`, folds, a pass that performs effects, and a pass from a tree
to a tree that keeps every byte.
