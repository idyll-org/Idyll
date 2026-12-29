# Intermediate languages: names and options

This covers what `lang!` writes beyond what
[DESIGN.md §5](DESIGN.md#5-lang-and-pass) introduces: how what it writes is
named, how a program is written and read, and the `with` options that ask it
to write more.

```idris
use Lingua (lang, pass)
```

## A production belongs to its sort

Two sorts may each have a production of the same name. A variable is an
expression and a variable is a pattern:

```idris
lang! {
  Shapes with modules, reflect
  Expr + Var { name : String }
  Expr + Lam { param : Pat, body : Expr }
  Pat + Var { name : String }
  Pat + Wild {}
}
```

Neither needs a prefix to keep them apart, because everything written for a
production is named for its language, its sort **and** itself. Every sort is
known before a field's type is read, so `Lam`'s `param : Pat` may come before
`Pat` is declared.

### Names

Every table language gets these:

| for                          | name                        | example               |
| ---------------------------- | --------------------------- | --------------------- |
| writing a node               | `new<Lang><Sort><Prod>`     | `newShapesExprLam`    |
| the same, from a place       | `new<Lang><Sort><Prod>At`   | `newShapesExprLamAt`  |
| reading a field              | `<lang><Sort><Prod><Field>` | `shapesPatVarName`    |
| a sort's kind                | `<Lang><Sort>Kind.<Prod>`   | `ShapesPatKind.Var`   |
| which production a node is   | `kind<Lang><Sort>`          | `kindShapesExpr a e`  |
| a node's fields at once      | `view<Lang><Sort>`, a `<Lang><Sort>View` | `viewShapesExpr a e` |
| where a node came from       | `span<Lang><Sort>`          | `spanShapesExpr a e`  |
| the production as a pattern  | `<lang><Sort><Prod>!{…}`    | `shapesExprLam!{param, body}` |

and, for the language, `ShapesArena`, `ShapesProgram`, `shapesArena p`,
`shapesRoot p`, a type per sort (`ShapesExpr`, `ShapesPat`, numbers into the
tables), the effect a program is written in, `ShapesWriting`, and
`writtenShapes`, which runs it.

The sort is always in the name, whether or not another sort has a production
called the same. Adding a `Var` to a second sort later renames nothing.

### Matching a node: pattern macros

A view holds a node's fields and nothing else. Where it came
from is read by `spanShapesExpr a e`, so a match never names it. For each
production `lang!` writes a pattern macro, its name the production's flat
name in lower case, that matches the view and binds the fields by position,
any pattern each:

```idris
@terminating
names : ShapesArena -> ShapesExpr -> Vector String
names a e =
  case viewShapesExpr a e of
    shapesExprVar!{name} -> V.singleton name
    shapesExprLam!{param, body} -> V.append (patNames a param) (names a body)

patNames : ShapesArena -> ShapesPat -> Vector String
patNames a p =
  case viewShapesPat a p of
    shapesPatVar!{name} -> V.singleton name
    shapesPatWild!{} -> V.singleton "_"
```

The macro is the package's, so a language's patterns may be used in any of
its modules. The view is still asked for (`viewShapesExpr a e`): Idyll has no
view patterns, so a pattern cannot itself read the tables.

### Names by module: `with modules`

`with modules` is read and does nothing. Idyll cannot write a module inside a
module, so `Shapes.Expr.newLam` and `Shapes.Pat.varName` are only their flat
names, `newShapesExprLam` and `shapesPatVarName`. A program names a
language's things by the flat names, and so does the code `pass!` writes.

### In a pass

Inside `pass!` neither is written. See
[passes.md](passes.md#which-production-a-case-is-for).

## Writing a program, and reading it

A program is written in the language's own effect, `ShapesWriting`: the
tables being written are the effect, not an argument. `writtenShapes` runs a
body that answers the root and freezes what it wrote into a program:

```idris
nested : () -> ShapesProgram
nested u = writtenShapes (\(u2 : ()) -> nestedRoot ())

-- `fun x -> fun _ -> x`.
nestedRoot : () -> Int ! ShapesWriting
nestedRoot u =
  let
    x = newShapesPatVar "x"
    wild = newShapesPatWild ()
    seen = newShapesExprVar "x"
    inner = newShapesExprLam wild seen
  in newShapesExprLam x inner
```

A node written like that comes from nowhere in the source. `newShapesExprLamAt
span x inner` says where it came from, a `Lingua.Span.Span`. Inside `pass!`
neither is needed: what a case writes is from the node the case is for.
`kindNewShapesExpr e` says which production a node just written is.

Each language has an effect of its own, so a pass that writes one language
and keeps a `State Int` of its own has each answered by its own handler.
`writingCore body` runs a body that answers something other than one root.

The readers read a finished program, an arena (`ShapesArena`). A pass reads
nodes of the target it has just written through the same effect: in a case,
a reader of the target is written with the node alone.

## Options: `with modules, reflect`

Options follow what the language extends or is read from, separated by commas:

```idris
lang! { pub Core extends Surface Expr - Bin Expr + Prim { op : String, args : Vector Expr } }
lang! { Shapes with modules, reflect … }        -- written out whole
lang! { pub Surface from Calc }                 -- read off a grammar
```

Each declaration states its own; a language does not inherit the options of
the one it extends.

### `with reflect`: a program as a `Datum`

`with reflect` makes the language's program `Reflect` (`Lingua.Data`), so a
program can be kept wherever a `Datum` can: in the interface a
[`make!`](build.md) unit exports, in a `persisted` query's answer, in a file
between runs.

```idris
backOf : Datum -> Result String ShapesProgram
backOf d = fromDatum d

-- backOf (toDatum (nested ())) is the same program back
```

A program is written as its tables are kept: its rows, and one list for each
column of values that are not numbers. It is a list per column and a number
per slot, not a datum per node, so its size follows the program's and no
more. Every field type kept in a column of its own (anything but a node, an
`Int` or a `Bool`) has to be `Reflect` itself.

A table language's `Arena` and `Program` also have `PartialEq` and `Debug`,
so a query can answer one and compare it with the one before.

### `with set`: writing a field again

`with set` writes a function per field, `setShapesExprVarName e "y"`, that
gives a node written already another value for it, in place. (A field that is a
list or a `Maybe` has none.) The value it had stays in the program's tables,
so two programs that read the same may not be `==`. It is for what is
only known once the node is made, a declaration's title say. Everything else
is better said when the node is written.

### Not in this port yet

- `subCoreExpr` (one node and what is under it, as a program of its own).
- `with reflect` for tree languages.

## Tree languages

A language that extends a grammar's language keeps its trees:

```idris
lang! {
  pub Paired extends Calc
  Expr + Pair { left : Expr, right : Expr }
}
```

It writes its kinds (`Paired.NodePair`, the grammar's tokens, `ErrorNode`,
`Eof`, `Unknown`), `Display`, `pairedIsTrivia`, `pairedIsToken`, and a reader
per production, `pairedPair : PairedNode -> Maybe (PairedNode,
PairedNode)`, which reads the fields off the node's children. A tree language's
node kind is its rule's, so it keeps one production per name and is named
flat. [examples/Calc](../examples/Calc/src/Grammar.idl) declares `Surface`,
`Core`, `Paired`, `Shapes` and `Depths`, and tests each.
