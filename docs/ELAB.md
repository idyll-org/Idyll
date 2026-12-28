# Elaborator reflection: derives written in Idyll

`@derive(Lexer)` on a data type runs an ordinary Idyll function while the
program is compiled. The function is given the declaration, reflected as
Idyll data, and answers the declarations to add beside it; those are then
renamed and type checked like any code written by hand. This is the
mechanism of Idris 2's `Elab` and Lean's metaprogramming, applied first to
derives: there is no second language, nothing a derive writes escapes the
checker, and a derive is a function you can test like any other.

Derives are built, in the Rust compiler (`compiler/idyllic/src/derive.rs`,
`compiler/idyllic/tests/derives.rs`, `lib/Std/src/Elab.idl`): what is marked
**(v1)** is so today. What says **Later**, or *next*, is not built: a derive
can't ask the compiler about types yet, `@derive` is the only place `Elab`
runs, and a derive runs again at every build. IdyllBoot/ runs them as
the Rust compiler does (*Bootstrap*).

## What a derive is

```idris
use Std.Elab

-- a derive: the declaration in, the declarations to add out
@pub
@derive_macro(Lexer)
deriveLexer : Data -> List Decl ! Elab
```

`@derive_macro(Lexer)` makes the function the derive `Lexer`, as
`#[proc_macro_derive(Lexer)]` does in Rust: `@derive(Lexer)` runs it. A
derive is imported by that name, the one written in `@derive`, and not by
its function's, which may be anything:

```idris
use Scythe (Lexer)

@derive(Lexer, PartialEq, Debug)
@pub
data Token
  = @regex("[ \t\r\n]+") @skip Whitespace
  | @token("+") Plus
  | @regex("[0-9]+") Number String
```

**Its name.** Derives have a namespace of their own, as Rust's macros do, so
a derive may have the name of a type or a trait beside it, and does where it
writes that trait's instances. One `use` then brings both: `use Std.Macro
(Reflect)` is the trait and the derive. In everything else a derive's name is
a name like any other. It is as visible as its function; `use M`, `use M.*`
and `use M.Lexer` bring it too; `@pub use` gives it on, so that a package may
offer at its root a derive written in one of its modules, or another
package's; and `@derive(Scythe.Lexer)`, with its path, needs no `use`. A
module written inside a file has its own `use`s, for derives as for the rest.
Importing the function, `use Scythe.Derive (deriveLexer)`, is importing a
function: it can be called, in a test say, and brings no derive.

`Display`, `Debug`, `PartialEq` and `PartialOrd` are written by the compiler
itself, and are in scope everywhere; no package may give one of those names to
a derive of its own. Any other name in `@derive(..)` is a derive function's.
**(v1)** Std has one, `Std.Macro`'s `Reflect` ([MACROS.md](MACROS.md)). The
four built in ones move to `Std` as `Elab` derives once compile-time
evaluation is fast enough that every `@derive(PartialEq)` in Std can afford
it.

**Staging (v1).** A derive must come from a package the current one depends
on (Std included): it has been checked and compiled before the package that
uses it is read. This is the rule Rust's procedural macros and Lean's
`initialize` have, and it is what keeps compilation a straight line: a
package never has to check part of itself, run it, and go back. Scythe's
derive lives in Scythe, and is used by Scythe's examples and by anyone
depending on Scythe. A derive used in its own package is not in scope, and the
error says where one has to come from.

## Reflected syntax: `Std.Elab`

A derive sees the declaration as it was written, after parsing and before
names are resolved: the same stage Idris 2's derives see (`TTImp`). It
answers syntax of the same kind, which the compiler then renames and checks.
The types, in `lib/Std/src/Elab.idl`:

```idris
-- A name. `Local` is a name as the module the declaration is in sees it:
-- the data type, its constructors, the names a derive defines. `Global` is
-- a path from a package's root, `Global ("Std" :: "Num" :: "Bits" ::
-- "bitAnd" :: Nil)`, which means that definition wherever the code lands,
-- whatever the module around it has brought into scope (see Hygiene).
data Name = Local String | Global (List String)

data Icit = Explicit | Implicit | Auto

data Lit = Unit | Int Int | Bool Bool | Str String | Char Char

-- `@token("+")`, `@skip`: an attribute's name and its literal arguments
data Attr = Attr String (List Lit)

data Visibility = Private | Super | Package | Public

data Term
  = Universe                       -- Type
  | Var Name
  | Lit Lit
  -- `(x : [g] a) -> b`: binder, plicity, grade, domain, codomain
  | Pi (Maybe String) Icit (Maybe Term) Term Term
  | Lam String (Maybe Term) Term
  | App Term Term
  | ImplicitApp Term Term          -- f {a}
  | Ann Term Term                  -- (e : t)
  | Hole                           -- _
  | Boxed Term                     -- [e], a promoted value
  | Inf                            -- the grade ∞
  | Range Term Term                -- the grade r..s
  | Eff Term Term                  -- a ! e
  | Row (List Term) (Maybe Term)   -- {E, F | e}
  | Let (List Decl) Term
  | Case Term (List Alt)
  | If Term Term Term
  | Tuple (List Term)
  | Array (List Term)              -- #[a, b]
  | Raw String                     -- source text, read as an expression

data Pat = Var String | Wild | Lit Lit | Con Name (List Pat) | Tuple (List Pat)

data Alt = Alt Pat Term            -- p -> e
data Clause = Clause (List Pat) Term   -- f p.. = e

data Param = Param String (Maybe Term)      -- a type parameter, and its kind

-- a constructor: its attributes, its name, and its fields (`C a b`), or its
-- full type (`C : a -> T a`)
data Ctor = Ctor (List Attr) String (List Term) | Sig (List Attr) String Term

-- the declaration a derive is given (and one it can answer)
data Data = Data (List Attr) Visibility String (List Param) (List Ctor)

-- what a derive answers
data Decl
  = Sig (List Attr) String Term     -- @pub @terminating f : a
  | Def String (List Clause)        -- f p.. = e, an equation per clause
  | DataDecl Data
  | Source String                   -- declarations as source text
```

Constructors live under their type, so `Lit`'s and `Pat`'s are written
`Lit.Int 1` and `Pat.Var "x"`: `use Std.Elab.Lit.*` would hide the types
`Int`, `Bool` and `Char`, and `Pat`'s `Var`, `Lit` and `Tuple` share their
names with `Term`'s.

Grades and effects are part of the reflected types because they are part of
the syntax: a binder's grade is the third field of `Pi`, `a ! e` is `Eff`,
and rows are `Row`. A derive that writes a function over a linear value
writes its grade, and the checker holds the result to it. The `Data` a
derive receives keeps the attributes on the type and on each constructor —
`@regex`, `@token`, `@skip` above — which the compiler otherwise ignores:
attributes it does not know are allowed on a data type and its constructors
only when the type has a derive to read them, so a misspelt attribute is
still an error everywhere else. `@cfg(..)` is never one of them: the parser
reads it wherever it is among a constructor's attributes, and a constructor
whose condition does not hold is gone, its attributes with it, before any
derive runs (TUTORIAL.md, "Conditional compilation: `@cfg`").

`Raw` and `Source` are the escape hatches: text the compiler reads with its
own parser, where it stands. They are there so that a derive can be written
before every corner of the syntax is reflected, and so that a generator that
already writes source (Scythe's) can become a derive without being
rewritten. Reflected terms are preferred: they cannot be misparsed.

Helpers in `Std.Elab` cover what nearly every derive does: reading the
declaration (`dataName`, `dataCtors`, `ctorName`, `ctorFields`, `ctorAttrs`,
`attrsNamed "token" (ctorAttrs c)`), the data type applied to its parameters
(`dataType`), building terms (`apps`, `arrow`, `global "Std.Num.Bits.bitAnd"`,
`local`, `str`, `int`), a signature and its equations at once (`fun`), the
`@pub` that makes a declaration as visible as the type (`visibilityAttrs`),
and rendering terms and literals as source (`renderTerm`, `renderLit`).

**(v1)** A binder's grade is reflected as the grade of its uses; Gerty's
second grade, `(x : (s, r) a)`, is not yet. A derive can answer every `Term`,
but is not given every one: `let`, `case`, `if` and sequence literals reach it
as `Raw` text, as does syntax with no constructor of its own (records,
handlers, auto applications). A tuple type, `(a, b)`, is the name `Local ","`
applied to its parts. `Name`, `Lit`, `Attr`, `Visibility` and `Pat` derive
`PartialEq` and `Debug`; `Term`, `Decl`, `Data` and what they are made of do
not.

## The `Elab` effect

```idris
@pub
effect Elab where
  -- give up: the derive's error, reported at the @derive
  fail : {a : Type} -> String -> a
  -- give up, reported at the named constructor (or the type)
  failAt : {a : Type} -> String -> String -> a
  -- a warning at the @derive, and carry on
  warn : String -> ()
  -- a name no other derive's output in this package has: `fresh "go"`
  -- answers `go'0`, then `go'1`, ...
  fresh : String -> String
```

`Elab` is an algebraic effect like any other, so a derive is a direct-style
function, `Data -> List Decl ! Elab`, that can call helpers with more
effects of its own (`Exn`, `State`) handled inside it. The compiler runs it
under `Std.Elab.runDerive`, a handler written in Idyll (`Std.Elab.elab`),
which turns failures, warnings and fresh names into the result the compiler
reads. The same handler runs a derive in a test, with no compiler:
`elab (\(u : ()) -> deriveLexer d) 0` is what it answered or how it gave up,
its warnings, and the next fresh number.

**Later.** Operations that need the compiler rather than a handler:
`lookupType : Name -> Term` (the type of a definition in a dependency,
quoted back as a reflected term), `lookupData : Name -> Data` (so a derive
for `T` can look at the field types' own declarations, as a structural
`Hash` derive must), `currentModule`, and `check : Term -> Term -> Elab ()`
to ask the checker about a term before answering it. They are answered the
way the reference interpreter answers the world's effects today
(`idyllic_world`): the machine stops at the operation, the compiler answers
it, and it carries on. At that point derives can see checked types, not
only syntax, and `Elab` can run in places other than `@derive`: a
`%runElab`-style top-level splice, and tactics in holes.

## How the compiler runs a derive (v1)

All of it is in the pipeline's front, between parsing and renaming
(`compiler/idyllic/src/derive.rs`):

1. **Find the derives.** The parser keeps, on each data type, the names in
   `@derive(..)` it does not write itself, the type's own attributes and its
   constructors' attributes.
2. **Reflect the declaration.** The data type is written as an Idyll
   expression that builds its `Std.Elab.Data` value.
3. **Check the call.** The derive is found as the renamer finds any name,
   through the module's `use`s or by its path; one that is not in scope is
   reported at the `@derive`, with the `use` that brings it. A small program
   of one expression, `Std.Elab.runDerive f (..)`, is checked against the
   package's dependencies, `f` being the derive's function; if that does not
   have the type `Data -> List Decl ! Elab`, that is reported there too.
4. **Run it.** The program is linked and run on the reference interpreter
   (`idyll-eval`, the CEK machine over Core), with a budget of steps and of
   memory, as a macro's (docs/MACROS.md). Its answer is a string: the
   declarations, rendered as source by `Std.Elab.render`, which parenthesises
   everything and writes every `Global` name as its full path.
5. **Read the result.** The text is parsed with the module's fixities and
   its declarations added to the module, right after the data type, as if
   written there. It is registered in the source map as a file of its own,
   `<derived Lexer for Token>`, so an error in what a derive wrote points at
   the line of derived code it is in.
6. **Check everything.** Renaming and type checking then see one module, and
   hold the derived code to every rule hand-written code is held to:
   grades, effects, totality and visibility.

Running a derive costs a check, a link and an interpretation of the derive:
some 0.4 s for Scythe's lexer derive on three patterns, at every build that
compiles the package. The next steps are: link once per package rather than
once per derive; keep a derive's output in the incremental store, keyed by
the declaration's text and the hash of the package the derive comes from, so
an unchanged module does not run its derives again; and run derives as
compiled code rather than on the reference interpreter.

## Hygiene

What a derive writes is spliced into the user's module, so two kinds of
capture are possible.

* **Its references** must mean what the derive's author meant. A reference
  is written `Global ["Scythe", "Scan", "found"]` and rendered as the full
  path `Scythe.Scan.found`, which resolves from the package root whatever
  the user's module has `use`d, so a user's own `found` cannot capture it.
  The package named must be one the user's package depends on directly;
  derives should reach their own helpers through their own package's path.
  (A path whose head is a local module of the user's package of the same
  name would still capture it; the fix is a root-anchored path form in the
  renamer, planned with `lookupType`.)
* **Its definitions** must not clash with the user's or with another
  derive's. Names a user is meant to call (`lexToken`) are `Local` and
  chosen by convention from the type's name, as Rust derives do; helper
  names come from `fresh`, which answers names with a `'` and a number that
  no other derive's output in the package has.
  An instance needs no name: it is called after its trait and its type, with
  their full paths (`#instance@Std/Macro.Reflect-App/Token`), and so types
  of one module may share a derive that writes one.

## Errors

* `fail msg` / `failAt ctor msg`: an error at the `@derive(Lexer)` or at the
  constructor, "derive Lexer: msg".
* The derive running out of steps or getting stuck (a bug in it): an error
  at the `@derive`, saying which.
* What a derive writes failing to parse: reported in the derived file, and
  at the `@derive` that wrote it. Failing to check: reported in the derived
  file, `<derived Lexer for Token>`.
* No derive of that name in scope: an error at the `@derive`, with the `use`
  that would bring it in, if a package this one depends on has one. Two of
  that name in scope, one that is private, one of the package's own, or one
  whose function has another type: an error there, saying which.
* `@derive_macro` on anything but a function's signature, with the name of a
  derive of the compiler's own, or with one the module has given already.

## Bootstrap

`IdyllBoot/` runs derives written in Idyll as the Rust compiler does
(`IdyllBoot/src/Derives.idl`, IdyllBoot/README.md's *Derives*): between
its parser and renamer, each found by its renamer
(`Rename.findDerives`), the declaration reflected, `runDerive` checked,
linked and run on its port of the reference interpreter (`Machine.idl`),
with the same steps and watch, and what it wrote read and added beside the
data type, every error the compiler's. The reflected types and
`runDerive` are Std's, so they are shared. `tests/boot.rs`'s
`boot_derives_as_this_compiler_does` holds what its derives write and say
to the compiler's, and packages that use derives are built and run by
both.

## Tooling

`idyll fmt` keeps a constructor's attributes in front of it, on its line;
in a `where` block, one written on a line of its own (`@cfg(fast)` over the
signature) stays there.
A data type's own attributes are lines of their own, as every attribute is.

## Scythe

[Scythe](https://github.com/idyll-org/Scythe)'s `Scythe.Derive.deriveLexer`
reads `@token`, `@regex`, `@skip`, `@priority` and `@virtual` off the
reflected constructors, and `@skip(..)`, `@utf8`, `@strict` and what to write
off the type, builds the automaton, and answers the lexer's functions
(`lexToken`, `lexTokenAll`, `foldToken`, `nextToken`, `reachToken` and the
state functions) as `Source`. It shares all but its entry with Scythe's
generator, which writes the same code to a file, for grammars kept outside
the program.
