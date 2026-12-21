# What `idyll` tells an editor

An editor that shows an Idyll file as more than text (Mira's Script panel is
the first) asks `idyll` about it with the commands here. Each reads one
`.idl` file and writes what it found, as text or, with `--json`, as one JSON
object. What is wrong with the file never makes a command fail: it is said in
the output (`"errors"` in the JSON), and the rest is still written, as far as
it can be. The exit status is non-zero only when the file cannot be read or
the arguments are wrong, and then the reason is on stderr and nothing is on
stdout.

Places in a file are byte offsets into it as it is on disk (its UTF-8
bytes), counted from 0, a span being `[start, end)`: the end not included.
Every JSON object written says what it is, and which version of it, in its
`"format"`: a reader can refuse a version it does not know.

## 1. `idyll tree FILE [--json]`

The file as a tree that loses nothing: its leaves, in order, are the file
again, byte for byte. Every token is a leaf, and so is every run of spaces and
line ends and every comment, and so are any bytes the lexer could not read.
Only the file is read: nothing is built or checked, no other file or package
is looked at (the file need not be in a package, and the package it is in
need not build), and nothing is fetched. A file that is not UTF-8 text
cannot be read. It is quick: the largest file of Std
takes about 30 milliseconds, start to end (see the end).

The tree is front/'s: the grammar of front/'s `Syntax.mw`, rule for rule, as
`idyll fmt` reads it (`idyllic-format`'s `tree`). Its nodes are what front/'s
`idyll tree` wrote, and so its output is what that wrote, line for line: a
reader of the one reads the other.

```
$ idyll tree src/Main.idl
== src/Main.idl
File
  VLBrace ""
  Comment "-- greeting"
  Whitespace "\n"
  LaidSemi
    VSemi ""
  Item
    Line
      Op
        Chain
          App
            Name
              LowerIdent "main"
      Whitespace " "
      Plain
        Equals "="
        Whitespace " "
        Op
          Chain
            App
              Number
                Decimal "1234567"
  VRBrace ""
  Whitespace "\n"
```

### The text

- A line `== <FILE>`: the file, as it was named on the command line.
- A line `error at <byte>: <message>` for each problem with the file, in the
  order of the file (none for a file with nothing wrong). The message is on
  one line.
- The tree, a node a line: a node of the grammar is its kind alone; a leaf is
  its kind, a space, and its text, quoted as Rust quotes a string (`{:?}`):
  in double quotes, with `\\`, `\"`, `\n`, `\r`, `\t`, `\0` and `\u{…}` for
  what is not written as itself. A node's children are on the lines after
  it, two spaces further in.

A node's span is not written: it is where its leaves are, counted from the
start of the file.

### The JSON

With `--json`, one object on one line:

```json
{"format":"idyll-tree/1","file":"A.idl","bytes":14,"errors":[],
 "declarations":[{"id":"value:f","role":"definition","kind":"value","name":"f","span":[6,13]}],
 "tree":{"kind":"File","span":[0,14],"children":[
   {"kind":"VLBrace","span":[0,0],"text":"","trivia":true},
   {"kind":"Comment","span":[0,5],"text":"-- hi","trivia":true},
   {"kind":"Whitespace","span":[5,6],"text":"\n","trivia":true},
   {"kind":"LaidSemi","span":[6,6],"children":[{"kind":"VSemi","span":[6,6],"text":"","trivia":true}]},
   {"kind":"Item","span":[6,13],"id":"value:f","role":"definition","children":[
     {"kind":"Line","span":[6,13],"children":[ ... ]}]},
   {"kind":"VRBrace","span":[13,13],"text":"","trivia":true},
   {"kind":"Whitespace","span":[13,14],"text":"\n","trivia":true}]}}
```

(that is `-- hi\nf x = x\n`, set out over several lines here, and with the
`Line`'s children left out).

- `format`: `"idyll-tree/1"`.
- `file`: the file, as it was named. `bytes`: its length.
- `errors`: each problem, `{"span": [s, e], "message": "..."}`, in the order
  of the file.
- `declarations`: each declaration of the file (below), in the order of the
  file, a member after what it is a member of.
- `tree`: the root, a `File` node. A node is `{"kind", "span", "children"}`;
  a leaf is `{"kind", "span", "text"}`, with `"trivia": true` if it is
  trivia (no `trivia` at all otherwise). A node that is a declaration also
  has its `"id"` and `"role"`.

Strings are JSON's: UTF-8, with `\"`, `\\`, `\n`, `\r`, `\t` and `\u00XX` for
the other control characters.

### Leaves

A leaf's kind is its token's, as front/'s lexer named them:

- names and operators: `LowerIdent`, `UpperIdent`, `QualLower` (`M.f`),
  `QualUpper` (`M.T`), `OpIdent`, `ConOpIdent` (`:+`), `BacktickIdent`,
  `Goal` (`?name`);
- literals: `Decimal`, `Binary`, `Octal`, `Hexadecimal` (an integer, by how
  it is written), `Float`, `Str`, `Char`, and a string with holes as
  `InterpStart` (`"a ${`), `InterpMid` (`} b ${`) and `InterpEnd` (`} c"`),
  the tokens of each hole between them;
- keywords: `Mod`, `Module`, `Use`, `Data`, `TypeUpper` (`Type`), `Let`,
  `In`, `Where`, `Effect`, `Handle`, `With`, `Case`, `And`, `Or`, `Of`,
  `If`, `Then`, `Else`, `Inf` (`inf`), `Infinity` (`∞`); `record`, `trait`,
  `instance`, `infixl`, `infixr` and `infix` are keywords only where the
  grammar says, and are `LowerIdent`s;
- punctuation: `LParen`, `RParen`, `LBrace`, `RBrace`, `LBracket`,
  `RBracket`, `Bang`, `Hash`, `BackSlash`, `Colon`, `Semi`, `Comma`,
  `Period`, `Equals`, `LArrow`, `RArrow`, `RFatArrow`, `Bar`, `Underscore`,
  `At`;
- trivia: `Whitespace` (a run of spaces, tabs and line ends: `\n`, `\r\n`,
  `\r` and form feeds alike) and `Comment` (`--` to the end of the line;
  Idyll has no other);
- the layout's: `VLBrace`, `VRBrace` and `VSemi`, the braces and semicolons
  the layout puts in where the indentation says a block opens, closes or
  goes on to its next item. They are leaves of no text, `""`, at the place
  the layout put them, so that a reader sees the blocks a program's meaning
  goes by. They are trivia too: an editor shows them as nothing;
- `Error`: bytes the lexer could not read as a token (a backtick alone, an
  unterminated string, a `}` that closes nothing), each as it is.

`trivia` is true of `Whitespace`, `Comment`, `VLBrace`, `VRBrace` and `VSemi`,
and of nothing else. Trivia goes where front/'s parser, Lingua, put it: before
a node opens, into the node around it; and otherwise into the node being
read. So comments before a declaration are its parent's (the `File`'s, or its
module's), not its own, and the spaces and comments at the start and end of
the file are the `File`'s.

### Nodes

A node's kind is the rule of front/'s grammar it is: one for each rule that
is not a choice between rules. These are all there are:

`File`, `Item`, `ModuleDecl`, `AttrLine`, `AttrArgs`, `AttrArg`, `AttrValue`,
`Line`, `WhereClause`, `Effects`, `Plain`, `Guards`, `Guard`, `WrittenSemi`,
`LaidSemi`, `DataDecl`, `Kind`, `Ctors`, `Ctor`, `PlainCtor`, `ParenCtor`,
`CtorSigs`, `CtorSig`, `RecordDecl`, `FieldDecl`, `TraitDecl`,
`InstanceDecl`, `InstanceName`, `EffectDecl`, `OpBlock`, `OpSig`, `OpAttr`,
`EffectAlias`, `UseDecl`, `FixityDecl`, `BareOp`, `ParenOp`, `UseAlias`,
`UseNames`, `UseName`, `Lam`, `LetE`, `CaseE`, `Alt`, `AltPlain`,
`AltGuards`, `AltGuard`, `IfE`, `HandleE`, `Clause`, `ClauseParam`, `Op`,
`Annot`, `Arrow`, `Constraint`, `Chain`, `Link`, `App`, `Name`, `AsTail`,
`Number`, `StrLit`, `CharLit`, `Hole`, `GoalA`, `TypeA`, `InfA`, `OpName`,
`Paren`, `BoxA`, `SeqA`, `SeqRest`, `Braced`, `BracedItem`, `FieldValue`,
`BraceRest`, `EqField`, `TailTerm`, `BraceMore`, `FieldVal`, `RecordLit`,
`DotA`, `AutoA`, `InterpA`, `InterpRest`, `InterpHole`, `EmptyRow`, `Error`.

A few things a reader of the tree wants to know of them:

- A file is `File`: its items, each an `Item`, and the `LaidSemi` (a `VSemi`)
  or `WrittenSemi` (a `;`) between them. An `Item` is its attributes, an
  `AttrLine` each, then what it declares: a `ModuleDecl` (its items under
  it), `DataDecl`, `RecordDecl`, `TraitDecl`, `InstanceDecl`, `EffectDecl`,
  `UseDecl`, `FixityDecl`, or a `Line`.
- A `Line` is an equation, a signature, or the program's expression: front/'s
  grammar reads them alike, a term (an `Op`) and then perhaps a `Plain`
  (`= e`) or `Guards`, and perhaps a `WhereClause`. Which it is is told by
  what is in it (the declarations below say it).
- A term is an `Op`: a `Chain` of operands (`App`s, each atoms applied to each
  other) and the operators between them (`Link`), flat as written, `a + b *
  c` one chain; and then an `Annot` (`: t`), an `Arrow` (`-> t`) or a
  `Constraint` (`=> t`). A pattern is read as a term.
- `Error` is an item the grammar could not read, its tokens (and the trivia
  among them) as they are: from where the item starts to the `;` or the
  layout's `VSemi` after it, or the next line that starts at the column of
  the file's items, whichever is first. The items after it are read on, so a
  file with a mistake in one declaration still has all its others. (A
  mistake inside a module written in the file makes the whole module an
  `Error`.)

Kinds are kept: a kind is not renamed or taken away within `idyll-tree/1`. A
new rule of the grammar may add a kind, and a reader should take a kind it
does not know as a node like any other.

### Errors

What the lexer says is wrong (an unterminated string, a bad escape, a
character no token starts with), what the layout says (a block indented
less than the one it is in), and what the parser says, in that order of the
file, the parser's left out where it is about a token the lexer has already
said is wrong. The parser stops at the first thing it cannot read, so a file
has at most one of its errors. Each is where its first label points, and its
message is the diagnostic's headline and that label's words, on one line:

```
error at 4: parse error: found '=' expected '.', atom, '{', '@', operator, ':', '->', '=>', ',', or ')'
```

Should the parser read a file that the tree's grammar has no rule for (the
two grammars are one in two places, and are compared on every program here),
the item is an `Error` node and the error says so.

### Declarations

Each declaration has an id, which outlasts edits elsewhere in the file (an
editor keeps what it shows of a declaration by it), made as Mira makes it:

- a value's signature and its equations share `value:<name>`, with the roles
  `signature` and `definition` (an operator's name is in parentheses,
  `value:(<+>)`; one defined by backticks, `` a `max` b ``, is `value:max`);
  an equation goes with the signature of its name before it, or with the
  equation just before it, and is a declaration of its own otherwise;
- a data type or a record is `type:<Name>`, each of its constructors
  `type:<Name>/<Constructor>` (`type:V/(:::)` for an operator) and each of a
  record's fields `type:<Name>/<field>`;
- an effect is `effect:<Name>`, each of its operations `effect:<Name>/<op>`;
- a trait is `trait:<Name>`, each of its methods `trait:<Name>/<method>`
  (its signature and its default sharing it, as a value's do);
- an instance is `instance:<its name>` (`instance loud : Show Bool`), or
  `instance:<its head>` (`instance:Show Int`), its tokens a space apart;
- a fixity is `fixity:<its operators>` (`fixity:<+>, (<->)`), a `use`
  `use:<what it says after use>` (`use:Std.List as L (map)`);
- what is declared in a module written in the file has its name under the
  module's: `value:Inner.f`, `type:Inner.T/C`;
- a second declaration of one id (an error, as Idyll has it, but a file being
  written has them) is `#2` after it (`value:f#2`), a third `#3`.

Each entry of `declarations` is `{"id", "role", "kind", "name", "span"}`:
`role` is `definition` or `signature`; `kind` is `value`, `type`, `effect`,
`trait`, `instance`, `fixity` or `use`, or for a member `constructor`,
`field`, `operation` or `method`; `name` is what the id names, without `#2`
(`Inner.f`, `(<+>)`, `Circle`, `Show Int`). Its `span` is the whole
declaration: its `Item`, with the attributes on it (`@pub`, `@native`)
but not the comments before it, which are trivia of what it is in; or, for a
member, the member's node (`y : Int`, `Circle Float`). An equation of a value
with a signature is an entry of its own, with the same id.

## Speed

`idyll tree` reads the file, lexes it, lays it out, parses it once for its
errors and reads it into the tree, and nothing else. Measured on a 4-core
Linux VM with the release build, the whole command from start to exit, the
mean of ten runs:

| File | Size | Text | `--json` |
|---|---|---|---|
| `lib/Std/src/String/Parse.idl`, Std's largest | 32 KB | 34 ms | 31 ms |
| `compiler/idyllic/src/prelude.idl` | 32 KB | 27 ms | 27 ms |
| `boot/src/Rename.idl` | 77 KB | 60 ms | 69 ms |
| an empty file (starting `idyll`) | 0 | 3 ms | 3 ms |

Of the 32 KB file's, the parser (for its errors) is 10 ms, the tree 4 ms,
lexing and the layout 1.5 ms, and writing the text 2 ms (the JSON 3 ms).
