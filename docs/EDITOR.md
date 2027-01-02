# What `idyll` tells an editor

An editor that shows an Idyll file as more than text (Mira's Script panel is
the first) asks `idyll` about it with the commands here; one that speaks the
Language Server Protocol starts `idyll lsp` (section 4), which answers from
the same; one that speaks the Debug Adapter Protocol starts `idyll dap`
(section 5). `idyll tree`, `idyll names` and `idyll rename` read one `.idl`
file, or the code cells of a literate `.lidl` one, and write what they found,
as text or, with `--json`, as one JSON object. What is wrong with the file
never makes a command fail: it is said in the output (`"errors"` in the JSON),
and the rest is still written, as far as it can be. The exit status is
non-zero only when the file cannot be read or the arguments are wrong, and
then the reason is on stderr and nothing is on stdout (but for a refused
`idyll rename --json`, which says why on stdout, as JSON).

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
takes about 40 milliseconds, start to end ([Speed](#speed)).

The tree is the one `idyll fmt` reads (`idyllic-format`'s `tree`): a node for
each rule of the grammar.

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

A leaf's kind is its token's:

- names and operators: `LowerIdent`, `UpperIdent`, `QualLower` (`M.f`),
  `QualUpper` (`M.T`), `OpIdent`, `ConOpIdent` (`:+`), `BacktickIdent`,
  `Goal` (`?name`);
- literals: `Decimal`, `Binary`, `Octal`, `Hexadecimal` (an integer, by how
  it is written; a negative number, `-1`, is one leaf, as the parser reads
  it), `Float`, `Str`, `Char`, and a string with holes as
  `InterpStart` (`"a ${`), `InterpMid` (`} b ${`) and `InterpEnd` (`} c"`),
  the tokens of each hole between them;
- keywords: `Mod`, `Module`, `Use`, `Data`, `Codata`, `TypeUpper` (`Type`), `Let`,
  `In`, `Where`, `Effect`, `Handle`, `With`, `Case`, `Cocase`, `And`, `Or`, `Of`,
  `If`, `Then`, `Else`, `Inf` (`inf`), `Infinity` (`∞`); `record`, `trait`,
  `instance`, `macro`, `infixl`, `infixr` and `infix` are keywords only
  where the grammar says, and are `LowerIdent`s;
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
and of nothing else. Trivia before a node opens goes into the node around it,
and any other into the node being read. So comments before a declaration are
its parent's (the `File`'s, or its module's), not its own, and the spaces and
comments at the start and end of the file are the `File`'s.

### Nodes

A node's kind is the rule of the grammar it is: one for each rule that is not
a choice between rules. These are all there are:

`File`, `Item`, `ModuleDecl`, `AttrLine`, `UseAttr`, `AttrArgs`, `AttrArg`, `AttrValue`,
`Line`, `WhereClause`, `Effects`, `Plain`, `Guards`, `Guard`, `WithRhs`,
`WithClause`, `WithPat`, `Ellipsis`, `MacroCall`, `MacroDecl`, `WrittenSemi`,
`LaidSemi`, `DataDecl`, `Kind`, `Ctors`, `Ctor`, `CtorAttr`, `PlainCtor`, `ParenCtor`,
`CtorSigs`, `CtorSig`, `RecordDecl`, `FieldDecl`, `TraitDecl`,
`InstanceDecl`, `InstanceName`, `EffectDecl`, `OpBlock`, `OpSig`, `OpAttr`,
`EffectAlias`, `UseDecl`, `FixityDecl`, `BareOp`, `ParenOp`, `UseAlias`,
`UseNames`, `UseName`, `Lam`, `LetE`, `CaseE`, `CocaseE`, `Alt`, `AltPlain`,
`AltGuards`, `AltGuard`, `IfE`, `HandleE`, `Clause`, `ClauseParam`, `Op`,
`Annot`, `Arrow`, `Constraint`, `Chain`, `Link`, `App`, `Name`, `AsTail`,
`Number`, `StrLit`, `CharLit`, `Hole`, `GoalA`, `TypeA`, `InfA`, `OpName`,
`Paren`, `BoxA`, `SeqA`, `SeqRest`, `Braced`, `BracedItem`, `FieldValue`,
`BraceRest`, `EqField`, `TailTerm`, `BraceMore`, `FieldVal`, `RecordLit`,
`DotA`, `AutoA`, `InterpA`, `InterpRest`, `InterpHole`, `EmptyRow`, `Error`.

A few things a reader of the tree wants to know of them:

- A file is `File`: its items, each an `Item`, and the `LaidSemi` (a `VSemi`)
  or `WrittenSemi` (a `;`) between them. An `Item` is its attributes, an
  `AttrLine` each (but a `UseAttr` for the `@pub` of a `use`, which goes on
  its line), then what it declares: a `ModuleDecl` (its items under it),
  `DataDecl`, `RecordDecl`, `TraitDecl`, `InstanceDecl`, `EffectDecl`,
  `UseDecl`, `FixityDecl`, `MacroDecl`, or a `Line`. A `DataDecl` is a
  `codata` type's too, its destructors `Ctor`s or `CtorSig`s. A `FieldDecl` or
  `OpSig` may start with `AttrLine`s of its own (`@cfg(..)` on a line before
  it). A `Ctor` or `CtorSig` starts with its attributes, `@cfg(..)` and those
  a derive reads (`@token("+")`) in any order: each a `CtorAttr` where it is
  on the constructor's line (`| @cfg(fast) Turbo`), or, in a block of
  signatures, an `AttrLine` where it is on a line of its own. An `AttrArg` is
  a name or a literal (`"+"`, `1`), then perhaps an `AttrValue` (`= Ctor` or
  `= "text"`) or its own `AttrArgs` (`all(unix, not(test))`).
- A `Line` is an equation, a signature, or the program's expression, read
  alike: a term (an `Op`) and then perhaps a `Plain` (`= e`), `Guards` or a
  `WithRhs`, and perhaps a `WhereClause`. Which it is is told by
  what is in it (the declarations below say it).
- A term is an `Op`: a `Chain` of operands (`App`s, each atoms applied to each
  other) and the operators between them (`Link`), flat as written, `a + b *
  c` one chain; and then an `Annot` (`: t`), an `Arrow` (`-> t`) or a
  `Constraint` (`=> t`). A pattern is read as a term.
- A `WithRhs` is `with e` and the equations under it ([VIEWS.md](VIEWS.md)),
  a `WithClause` each, whose patterns after a `|` are `WithPat`s and whose
  `...` is an `Ellipsis`.
- A macro's call, `name!(..)`, is a `MacroCall`, and a pattern macro's
  declaration a `MacroDecl` ([MACROS.md](MACROS.md)): their insides are
  tokens, not terms.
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
message is the diagnostic's headline and that label's words, on one line. Of
`f = (x` with ` = 1` on the next line:

```
error at 8: parse error: found '=' expected '.', atom, '{', '@', operator, ':', '->', '=>', ',', ')', or identifier
```

Should the parser read something the tree's grammar has no rule for (the
grammar is written twice, in the parser and in `idyllic-format`, and the two
are compared on every program here), the item is an `Error` node and the error
says so.

### Declarations

Each declaration (but a pattern macro's) has an id, which outlasts edits
elsewhere in the file (an editor keeps what it shows of a declaration by it),
made as Mira makes it:

- a value's signature and its equations share `value:<name>`, with the roles
  `signature` and `definition` (an operator's name is in parentheses,
  `value:(<+>)`; one defined by backticks, `` a `max` b ``, is `value:max`;
  a type alias, `Player : Type` with `Player = (String, Int)`, is a value
  too, `value:Player`, as `idyll names` has it);
  an equation goes with the signature of its name before it, or with the
  equation just before it, and is a declaration of its own otherwise;
- a data type, a codata type or a record is `type:<Name>`, each of its
  constructors (or destructors) `type:<Name>/<Constructor>` (`type:V/(:::)`
  for an operator) and each of a record's fields `type:<Name>/<field>`;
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
`trait`, `instance`, `fixity` or `use`, or for a member `constructor` (a
codata type's destructor too), `field`, `operation` or `method`; `name` is
what the id names, without `#2` (`Inner.f`, `(<+>)`, `Circle`, `Show Int`).
Its `span` is the whole declaration: its `Item`, with the attributes on it
(`@pub`, `@native`) but not the comments before it, which are trivia of what
it is in; or, for a member, the member's node (`y : Int`, `Circle Float`). An
equation of a value with a signature is an entry of its own, with the same id.

## 2. `idyll names FILE [--json]`

Every name the file binds, every name it uses, and the type of each: what an
editor needs to show a definition's uses, go from a use to its definition, and
say what a value is -- Mira types a wire between two boxes by the type of
what it carries.

The file is read as a module of its package: the package whose `Idyll.toml`
is above it (or, with none, the directory its `src/` is in). The package's
other modules are read with it, and the packages it depends on are compiled as
a build compiles them, each read back from the build's cache when it has not
changed. Nothing is fetched: a dependency that is not on disk
already is said in `errors`, and the file is then read on its own. A file in
no package, or one that is none of its package's modules, is read on its own,
with Std, as `idyll run FILE` reads it. The package is renamed and type
checked, all its modules at once; nothing is lowered or run, and nothing is
written.

```
$ idyll names Main.idl
== Main.idl
4:1 value double : (_ : [1] Int) -> Int  [value:double], 2 uses
4:8 parameter n : Int, 1 use
7:1 value all : List Int  [value:all], 1 use
1:27 uses value Std.Collections.List.map : {e : Effect} -> {a : Type} -> {b : Type} -> (a -> b ! e) -> List a -> List b ! e
3:10 uses type Prelude.Int
...
```

That is of this file:

```
use Std.Collections.List (map)

double : Int -> Int
double n = n * 2

all : List Int
all = map double #[1, 2]
```

The text is for a person: a line `== <FILE>`; a line `error at <line>:<column>:
<message>` for each error; each definition, where it is (line and column,
from 1), what it is, its name, its type and its declaration's id if it has
them, and how many uses it has in the file; then each use of a name from
elsewhere.

### The JSON

```json
{"format": "idyll-names/1", "file": "Main.idl",
 "errors": [],
 "definitions": [
  {"id": 0, "name": "double", "kind": "value", "span": [52, 58], "declaration": "value:double", "type": "(_ : [1] Int) -> Int", "local": false},
  {"id": 1, "name": "n", "kind": "parameter", "span": [59, 60], "declaration": null, "type": "Int", "local": true},
  {"id": 2, "name": "all", "kind": "value", "span": [85, 88], "declaration": "value:all", "type": "List Int", "local": false}],
 "references": [
  {"span": [26, 29], "external": {"module": "Std.Collections.List", "name": "map", "kind": "value", "type": "{e : Effect} -> {a : Type} -> {b : Type} -> (a -> b ! e) -> List a -> List b ! e"}},
  {"span": [32, 38], "definition": 0},
  {"span": [41, 44], "external": {"module": "Prelude", "name": "Int", "kind": "type", "type": null}},
  {"span": [48, 51], "external": {"module": "Prelude", "name": "Int", "kind": "type", "type": null}},
  {"span": [63, 64], "definition": 1},
  {"span": [65, 66], "external": {"module": "Prelude", "name": "*", "kind": "method", "type": "{a : Type} -> {auto self : Mul a} -> (_ : [1] a) -> (_ : [1] a) -> a"}},
  {"span": [70, 73], "definition": 2},
  {"span": [76, 80], "external": {"module": "Prelude", "name": "List", "kind": "type", "type": "(a : Type) -> Type"}},
  {"span": [81, 84], "external": {"module": "Prelude", "name": "Int", "kind": "type", "type": null}},
  {"span": [91, 94], "external": {"module": "Std.Collections.List", "name": "map", "kind": "value", "type": "{e : Effect} -> {a : Type} -> {b : Type} -> (a -> b ! e) -> List a -> List b ! e"}},
  {"span": [95, 101], "definition": 0}]}
```

- `format`: `"idyll-names/1"`. `file`: the file, as it was named.
- `errors`: each error the lexer, the parser, the renamer or the checker found
  in this file, `{"span": [s, e], "message": "..."}`, in the order they were
  found. One that is about no place in the file (a dependency that is not
  there) has the span `[0, 0]`.
- `definitions`: one for each place in the file a name is bound, in the order
  of the file:
  - `id`: its index here, which `references` point at.
  - `name`: as it is written there; an operator without its parentheses.
  - `kind`: at the top level `value`, `type` (a data type or a record),
    `constructor`, `field` (a record's), `effect`, `operation` (an effect's),
    `trait`, `method` (a trait's), `instance` or `derive` (the name in a
    `@derive_macro(Lexer)`, bound there); inside a definition
    `parameter` (a lambda's, an equation's, a function type's, a handler
    clause's), `let` or `pattern` (a variable a pattern binds, which an
    equation's own parameter is where the definition has guards or several
    equations).
  - `span`: where the name is bound: a definition's first equation, a
    constructor's or a field's name in its type's declaration, a method's in
    its trait. A definition's signature and its other equations are among
    its `references`.
  - `declaration`: a top-level one's id in Mira's scheme (that of `idyll
    tree`'s `declarations`): `value:<name>` (an operator in parentheses,
    `value:(<+>)`), `type:<Name>`, `type:<Name>/<Constructor>`,
    `type:<Name>/<field>`, `effect:<Name>`, `effect:<Name>/<op>`,
    `trait:<Name>`, `trait:<Name>/<method>`, `instance:<its name, or its
    head>`, `derive:<Name>`; under the module's name for a module written inside the file
    (`value:Inner.f`); `#2`, `#3` after a second and a third of one id. A
    local's is `null`.
  - `type`: its type as the checker worked it out, printed as the compiler's
    diagnostics print one (a data type's or an effect's is its kind, a
    record's field's is its projection's, `(self : Point) -> Float`); `null`
    where the checker could not work it out (an error there), and for a
    function type's parameter, a `let [x]`'s and a handler clause's.
  - `local`: whether it is bound inside a definition.
- `references`: each use of a name in the file, in the order of the file:
  `{"span", "definition": <id>}` for a name bound in the file, or
  `{"span", "external": {"module", "name", "kind", "type"}}` for one bound
  elsewhere: another module of the package (`"module": "Geometry"`, the root
  module by the package's name), a package it depends on (`"Std.Exn"`), or
  the prelude and the builtins (`"Prelude"`). Its `kind` and `type` are as a
  definition's. A use written with its path, `Geometry.area`, spans only its
  name, `area`. A name in a `use`'s list is a use; so is a definition's name
  in its signature, and in each of its equations after the first. One place
  may mean two things -- `Point { x = 1.0 }` is the record's type and its
  constructor, `use Std.Macro (Reflect)` a trait and a derive -- and is then there once for each.

Some of what the renamer resolves is not written in the file at all, but
made by the parser from what is: a record's projections, a trait's methods,
its record and its defaults, an instance. Those are said where what they were
made from is, and only where that is written as their name: a trait's method
is one definition, of kind `method`, though the trait's record has a field of
that name too. An instance with no name of its own is the definition of its
head, `instance:Describe Shape`.

A file that does not parse has its parse errors and nothing else: no name of
it is resolved. A module of its package that does not parse is read as if it
were empty, so the names of it the file uses are not in scope.

## 3. `idyll rename FILE --at BYTE --to NEW [--json] [--write]`

Renames the name written at byte `BYTE` of the file (the name whose span holds
it, or ends at it) to `NEW`, wherever it is meant: its definition, its
signature and every equation, every use of it in the file, and, for a name
another module may see (`@pub`, `@pub(pkg)`), every use of it in the other
modules of the package -- in a `use`'s list, unqualified, and with its path
(`Geometry.area` becomes `Geometry.size`). What is bound at one place is
renamed together: a trait's method with its record's field and its default,
and its equations in each instance; a record's field with its projection; a
data type with the constructor of the same name (a record's). A fixity
declaration of the package, `infixl 6 <+>`, is renamed with the operator.

The package is read as `idyll names` reads it, and renamed, but not checked.
The edits are said, sorted by file and then by place, each file as a path from
the current directory if it is under it; with `--write` they are made too.

```
$ idyll rename Main.idl --at 33 --to twice --json
{"format": "idyll-rename/1", "edits": [
  {"file": "Main.idl", "span": [32, 38], "text": "twice"},
  {"file": "Main.idl", "span": [52, 58], "text": "twice"},
  {"file": "Main.idl", "span": [95, 101], "text": "twice"}]}
```

Without `--json`, an edit a line: `Main.idl 32..38 -> twice`.

It refuses, with exit status 1, the reason on stderr and with `--json` on
stdout as

```json
{"format": "idyll-rename/1", "error": "renaming `double` to `all` would clash: duplicate binding of all"}
```

when:

- there is no name at `BYTE` (or only an instance with no name of its own);
- `NEW` is not a name of the same class as the old one: a lower-case name,
  an upper-case name, an operator, or a constructor operator (one starting
  with `:`);
- `NEW` is a keyword, or punctuation the language has a use for (`->`), or a
  word the parser reads as a keyword where a declaration starts (`trait`,
  `instance`, `record`, `infixl`, `infixr`, `infix`, `return`);
- the name is defined outside the package: in Std, the prelude, or a package
  it depends on;
- the package would not mean what it did. The package is renamed again with
  the edits made, and every use of every name compared with what it was:
  a new error is a clash (`would clash: duplicate binding of all`, two names
  in one scope); a use of the renamed name that would mean something else is
  the new name shadowed there (`would change what `s` means at Main.idl:8:20:
  another `s` is in scope there`); a use of another name that would now mean
  the renamed one is a capture (`would capture the use of `map` at
  Main.idl:7:7`).

Nothing is written when it refuses. A package that depends on this one is not
looked at: a `@pub` name renamed in a library is renamed in the library.

## 4. `idyll lsp`

Idyll's language server, on standard input and output: the
[Language Server Protocol](https://microsoft.github.io/language-server-protocol/),
3.17, its messages framed by `Content-Length` headers. `--stdio` (which
editors' clients add) is taken and changes nothing. Started with nothing to
read, it exits at once, with status 0: that is how the VS Code extension
asks an `idyll` whether it serves (`editors/vscode/src/resolve.js`).

Each file the editor opens is read as a module of its package as `idyll
names` reads it (the package's other modules with it, its dependencies
compiled, nothing fetched). The editor's text counts, saved or not, for
every module of the package it has open.

What is asked about a module (hover, highlighting, hints, lenses,
completion, definitions) is answered from its part of the package alone:
the modules that import each other in a circle with it (see
`compiler/idyllic/src/parts.rs`), renamed and checked against the parts they
import as they were compiled before, which the server keeps. After an edit,
the edited module alone is parsed again and its part alone checked: in Std,
a part is a module or two, and an answer takes a fraction of a second
however big the package (`compiler/idyllic/src/editing.rs`). What is about
every place a name is (references, renaming) is answered from the package
renamed and checked whole, as the three commands above read it. A package
that is one part, or whose modules clash, is read whole for everything.

Its problems are those its parts have, each part checked again once what
it is made from has changed (its modules, or a part it imports) and the
rest read back: as a build checks them, and so what `idyll build` says.
They are published once the editor has been quiet for 150 milliseconds,
a part at a time, stopping for anything the editor asks in between.

A request the editor has cancelled (`$/cancelRequest`) is answered with the
protocol's RequestCancelled, and one about a file it has changed since
(semantic tokens, hints, lenses, highlights, a hover) with ContentModified,
without analysing the file for either: typed a key at a time, a file is
analysed for the last key, not for each. Such a request about a file
changed in the last 150 milliseconds waits that long for the next key. The
compiler stopping on a file half written is answered as an error of that
request, and the server goes on.

Requests may come before the editor says it is `initialized`, and are
answered as any other; one the server does not serve is answered with the
protocol's MethodNotFound.

Positions are in UTF-16 code units along a line, as the protocol has them,
or in bytes where the editor offers `utf-8` in
`general.positionEncodings`.

### A literate file

A literate module (`.lidl`, [LITERATE.md](LITERATE.md)) is served as a
`.idl` one is. Every request reads its code cells, with the rest of the
file as space, so positions are the file's own and need no mapping: hover,
definitions, references, rename, completion, hints, lenses and colours are
about its code, and its prose is coloured, outlined and answered about by
nothing. What is wrong with its Markdown (a cell of no kind, a cell
indented into a list) is published with its other problems. Formatting
sets out its code cells, each on its own, and leaves the rest alone.
`idyll tree`, `idyll names` and `idyll rename` read it the same way, and
`rename --write` edits only its code.

### A file that does not parse

What the server knows of a module is what the compiler made of it the last
time it parsed. While it does not, the places outside what has changed since
are where they were, moved by the edit, and requests about them are answered
as before: hover, definitions, references, highlights, hints and colours.
A place inside the change is known by nothing. Rename is refused until the
module parses again.

### What it does

- **Diagnostics** (`textDocument/publishDiagnostics`): each error and
  warning of the package, in the module of its first label, with its other
  labels as related places and its help after its message. A diagnostic
  with no place of its own is put on the name it is about (the one it
  quotes in backticks, or the one its message ends with), where that name
  is bound in the package, or else used. A `@test` that is not `() -> ()`
  is an error at its name, as `idyll test` would say it, though checking a
  package as a library does not look; one about no name (a dependency
  that is not there) is at the top of the package's root module. One about
  the prelude alone is not said. Each module of the package is told, open
  or not, and each open file is told, if only that nothing is wrong. An
  error in one module is never drawn in another.
- **Lints** (in the same `publishDiagnostics`): what `idyll lint` finds
  in each open file (docs/LINT.md), once the checker is done with its
  package, with its package's `[lint]` table. Each has `source` `idyll
  lint`, its rule as its `code`, and the style guide's rule as its
  `codeDescription`; a hint has severity 4, which an editor draws faintly.
  A file not open is not linted, nor is a literate one.
- **Code actions** (`quickfix` and `source.fixAll.idyll`): for each lint
  in the range asked about, a quick fix for each of its fixes, the safe
  one preferred and an unsafe one saying so in its title; and, if the file
  has any safe fix, "Fix all safe lints in the file", one edit of the
  whole file as `idyll lint --fix` would write it (but for the package
  being checked again, which `--fix` does).
- **Hover**: on a name, its type as the checker worked it out (or as the
  package that gives it compiled it), and so for a type its own
  (`Int : Type`, `List : (a : Type) -> Type`, and `a : Type` for a
  variable of a signature); what it is (`value`, `type`, `constructor`,
  ... as `idyll names` has kinds, or `built-in type` for one of the
  compiler's own); the module it is from if it is not this one; and the
  `--` comment just above its declaration (above its signature, for a
  value with one), in the package or in Std; a local's comment is not
  looked for. Off a name, the type of the innermost term over the cursor
  the checker gave one; over a space or a comment, nothing. VS Code leaves
  room at the right of every hover, any language's, for its copy button.
- **Definition**: where the name is bound: in the file, in another module
  of the package, or, for one from Std or the prelude, in its source,
  written out (once, unchanged after) to a directory of the user's cache
  named for those sources, `idyll/std-<hash>` (under `$XDG_CACHE_HOME` or
  `~/.cache`, `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows).
  A `@native` is gone to at its declaration. What is built in, with no
  module to define it (`Int`, `Bool`, `True`, `and`, `intLt`, `++`), is
  gone to at its name in the comment of Std's `Prelude` that says so. A
  module's name, in a `use`'s path or as a `use ... as` calls it, goes to
  the top of the module; the type a constructor is written with
  (`Slot.Empty`), to the type; what an instance gives for a method, to the
  trait's method; and a field a record is made with, to the field. A name
  another package gives has no definition yet.
- **References** and **document highlights**: every place the package names
  what the name at the cursor means (and what is bound at the same place:
  a trait's method and its record's field), with or without its binding, as
  `context.includeDeclaration` says; highlights in the file alone, a
  binding as a write.
- **Rename** (and `prepareRename`): `idyll rename`'s edits, by file; its
  refusals are the request's error, said as it says them.
- **Completion** (`.`, `>` and a space trigger it): each offer replaces
  the word being written, from its start to the cursor (a `textEdit`, and
  its label as `filterText`). Where the cursor is decides what is offered:
  - after `x |>`: what `x` can be piped into, by the checker's types
    (implicit and `auto` binders, grades and effects aside): a function that
    takes `x`'s own type as its only argument or its last
    (`xs |> foldl f z`), then one that takes it first of several, then the
    same for one that takes any type (`show`); among each, what the module
    that declares `x`'s type gives comes first (`V.map` after a `Vector`,
    offered under the file's alias for that module, or its path, where it
    is not in scope unqualified, and filtered by its last segment), then
    the definition's locals, the file's own, what it imports and the
    prelude's; operators are left out. After `x |> V.`, what `V` gives that
    `x` can be piped into, ranked the same. Both are `isIncomplete`, so
    that the editor asks again as the name is typed. The file is read with
    the pipe and the name after it taken out, so that `x` is a term with a
    type;
  - in a `use`'s path, the modules one segment under what is written (Std's,
    the package's, its dependencies'); in its `( )`, what that module gives;
  - after a module's path or its `use ... as` alias and a `.`, what that
    module gives (another package's: what it declares `@pub`); after a type's
    name and a `.`, its constructors;
  - anywhere else, the locals of the definition the cursor is in, then the
    file's own definitions, then the names it uses from elsewhere (what it
    imports), then the prelude's, and the keywords, each with its type as
    `detail`, ordered by `sortText` in that order. In a definition half
    written, which does not parse, what it binds as written (its name and
    parameters before its `=`, each `let`'s, each lambda's, each
    alternative's) is first.
- **Document symbols**: the declarations of `idyll tree`, one for each id (a
  value's signature and equations together), a type's constructors and
  fields, an effect's operations and a trait's methods under it; `use`s and
  fixities left out.
- **Workspace symbols**: what the REPL's `Ctrl-F` finder finds for the query
  (`idyll::find`: by name, fuzzily; by type, for a query such as
  `Int -> String` or `: Bool`), among the declarations of every package
  open, the prelude's, and those of Std and each dependency: the best 100,
  each named by its last segment, its module the `containerName`, and its
  location where it is declared (Std's and the prelude's in their sources,
  written out as for a definition).
- **Semantic tokens** (`full`): keywords, comments, strings, numbers,
  `True` and `False` (`boolean`), operators, and attributes and goals,
  `?name` (`decorator`), from the tree. The keywords are the compiler's own list
  (`compiler/idyllic-lexer/src/keyword.rs`): a reserved word anywhere, and a
  soft one (`record`, `return`, `auto`) where the parser reads it as a
  keyword. Each name by what it resolved to: `parameter`, `variable` (a
  pattern's, a value or a `let` that is no function), `function`, `method`,
  `property` (a field), `enumMember` (a constructor), `event` (an effect's
  operation), `type`, `interface` (a trait, an effect), `macro` (a macro's
  name where it is declared, and with its `!` where it is called), and
  `namespace` (a module, where it is declared, used, or before a name; the
  type a constructor is written under, `Shape.Circle`, is a `type`). A name
  nothing resolved, as in a file that does not parse, is what the module
  last knew it as, or what the file itself declares, or else a `variable` or
  a `type` by its first letter, so that no name is without a token. A
  literate file's run cells and sketches are coloured the same way.
  Modifiers: `declaration` where the name is bound, `defaultLibrary` for
  Std's and the prelude's. The VS Code grammar colours a file until the
  first answer, with the same keywords.
- **Inlay hints**: after each `parameter` and `let` (as `idyll names` has
  kinds) that has no type written after it and does not start with `_`, the
  type the checker gave it, `: T` (cut at 60 characters, the whole in its
  tooltip), as label parts: each type named in it that is declared somewhere
  (in the package, the prelude or Std; not a builtin such as `Int`) a part of
  its own with its declaration's `location`, which an editor makes a link.
  And before each term that the checker put a `delay` or a `force` around
  (see `Std.Thunk`), the word `delay` or `force`, so that what is put off,
  and where it is worked out, stays in sight.
- **Code lenses**: "▶ Test" above the first line of the declaration after
  each `@test`, running the editor's command `idyll.testFunction` with
  `{uri, test}`, `test` the test's whole name as `idyll test --exact` takes
  it (`Module.name`, or the bare name in the root module); and "▶ Debug"
  above the line naming each top-level function (one whose type is an
  arrow), running `idyll.debugFunction` with `{uri, name, params, signature,
  line}`: its parameters' names as its first equation writes them, its type,
  and that line, from 0. A test's Test lens comes before its Debug lens.
  While the file does not parse, there are Test lenses only. (The VS Code
  extension shows Debug lenses only where `idyll.debugFunction` is a
  command, a debugger's.)
- **Formatting**: `idyll fmt` of the editor's text, as one edit of the
  lines that change, from the first to the last of them; none if it is set
  out already or does not parse.
- **`idyll/ir`** (the server's own request): `{textDocument, position, ir}`,
  `ir` being `hir`, `core`, `cut` or `axcut`, answered with `{text, focus}`:
  the top-level definition the cursor is in, as that IR has it (the IR of
  the whole module if it says nothing of that definition), and the ranges in
  `text` where the word at the cursor is named (alone, or as `word_12`,
  `word@12`). The module is compiled in its package, with its other modules
  and its dependencies, as a build compiles it (`idyllic::inspect::
  package_stage`); a package of declarations alone is given `()` as its
  program, as the REPL's `:ir` gives a block. AxCut is the runtime's
  (`glade`), and says so where there is none. A package with errors gives
  `-- no <ir>: ...` with the first of them.

Two suites hold it to this: `idyll-driver/tests/lsp.rs` drives the binary
over its standard streams, and `editors/vscode/test/e2e` (`npm run
test:e2e`) asks the real VS Code, through the extension, for each feature.

The server watches nothing itself: the editor tells it (as the VS Code
extension does) when a `.idl` or `.lidl` file, an `Idyll.toml` or a lock file
changes on disk. A module not open is read again; a manifest, a lock, or a
module made or removed has every package read again.

## 5. `idyll dap`

Idyll's debugger, on standard input and output: the
[Debug Adapter Protocol](https://microsoft.github.io/debug-adapter-protocol/),
its messages framed as the language server's are. Started with nothing to
read, it exits at once, with status 0, which is how the VS Code extension
asks an `idyll` whether it debugs. How the debugger works, and what it does
not do yet, is `docs/DEBUGGER.md`.

It answers `initialize` itself, and keeps what else comes before `launch`.
The launch names what to debug: `program`, a package's directory or a
`.idl` file (the directory `cwd` names, or the current one, when left out),
and `package`, a member of a workspace, as `idyll run -p` does. It is built
as `idyll build --debug-info` builds it, with the `debug` profile, on Glade:
a `"release": true` launch, or a package whose `[profile.debug]` runs on
Silo, is refused, since native code is not debugged (`"backend": "glade"`
overrides the manifest). Its Cut is written to
`target/debug/cut/<Name>.cut` (to a directory of the system's temporary one
for a file in no package), and the session is handed to `glade dap`, found
as `idyll run` finds `glade` (`IDYLL_GLADE`, `idyll.glade`, beside `idyll`,
the path): it is told `initialize` again (its answer is not passed on, the
editor having had one), the launch with `program` naming the Cut, and what
was kept; from there every message goes through as it is, both ways, until
either side ends. The program runs in `cwd`, with `env` added to the
environment, and is given `args`.

A launch's `entry` debugs one function rather than `main`: `function`, by
its name, its path in the package (`Math.double`) or its Cut symbol, with
`file`, the `.idl` file it is in, to choose between two of one name; and
`args`, its arguments. The function is kept in the Cut whether or not
`main` uses it. Each argument that is a simple Idyll literal -- an integer,
a float, a string, a character, `True` or `False`, `()` -- of what the
parameter takes is written as Cut (`"a\n"`, `-1.5`, `true`, `unit`); any
other is passed as it is, to be read as Cut. Where the function's type
says plainly how what it answers is represented (`Int`, `String`, a data
type, a function), `result` is filled in, so that its value is shown when it
returns.

A build that fails is a `launch` that fails: what the compiler said, as
`idyll build` says it, is an `output` event on the debug console's error
stream, and the answer's message.

## Speed

### `idyll tree`

`idyll tree` reads the file, lexes it, lays it out, parses it once for its
errors and reads it into the tree, and nothing else. Measured on 2026-12-25 on
a 4-core Linux VM shared with other work, the whole command from start to
exit, the best of forty runs:

| File | Size | Text | `--json` |
|---|---|---|---|
| `lib/Std/src/Http.idl`, Std's largest | 57 KB | 36 ms | 36 ms |
| `IdyllBoot/src/Rename.idl` | 107 KB | 93 ms | 97 ms |
| an empty file (starting `idyll`) | 0 | 2 ms | 2 ms |

### `idyll names` and `idyll rename`

Both take as long as checking the package does, less what is read back from
the cache: about 0.4 seconds for `examples/MiniML/src/Main.idl` (a package of
five modules, 780 lines), measured as above. The first run anywhere compiles
Std, which takes some seconds, and keeps it (in `$IDYLL_HOME/cache`) for every
run after it.
