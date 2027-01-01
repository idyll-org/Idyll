# 5. Modules, packages, names and scope

**Status: draft.** This chapter says how the source text of a program is
divided into packages and modules, what is in scope where, what each name
written in a program refers to, who may see a declaration, and in what
order declarations are taken. It is the work of the **renamer** (the pass
after parsing, `compiler/idyllic-rename`, `IdyllBoot/src/Rename.idl`) and
of the **dependency pass** after it (`compiler/idyllic-scc`,
`IdyllBoot/src/Scc.idl`). The driver's reading of packages from disk
(`idyll-driver`, `IdyllBoot/src/Graph.idl`) is given only as far as it
decides what the modules are and what they are called.

## 5.1 Overview

A **program** is a **package** together with the packages it depends on.
A package is a set of **modules**, one of them its **root**; every package
depends on the standard library, `Std`, except `Std` itself. Each module
is a **namespace**: the names it declares are its own, and another
module's names reach it only through a `use` (§5.6) or written with their
path (§5.5.4). Every module also sees the **prelude** (§5.4) and the
built-in names (§5.5.1).

The renamer takes every module of a package at once, so that any module
may mention any other, including one that mentions it back. It gives each
binder a fresh **unique**, resolves every use of a name to the unique of
the binder it refers to (or to several, §5.7), and refuses what §5.12
lists. The dependency pass then orders the definitions so that each comes
after what it uses (§5.11).

## 5.2 Packages

### 5.2.1 A package on disk

A package is a directory *D* holding a directory `src/` of module files
and, optionally, a manifest `Idyll.toml`:

```
App/
  Idyll.toml
  src/
    Main.idl
    Syntax.idl
    Geometry/
      Shapes.idl
```

A **module file** is a file whose name ends in `.idl`, or `.lidl` for a
literate module (Markdown whose code cells are the module; how the cells
are read is the driver's, `compiler/idyllic/src/literate.rs`). Every module
file under `src/`, at any depth, is a module of the package.

A single `.idl` file given on its own (`idyll run Hello.idl`) is a package
of one module, its root, named after the file's stem.

### 5.2.2 Module paths

A module's **path** is a sequence of names, the segments by which a `use`
reaches it:

- the root module has the empty path;
- `src/S₁/…/Sₙ/F.idl` (or `.lidl`) has the path `S₁.….Sₙ.F`.

Every directory under `src/` and every module file's stem must be a
**module name**: an ASCII upper-case letter followed by ASCII letters and
digits (PascalCase, the `UPPER_IDENT` rule of §2 without `_` and `'`). A
file or directory that is not is refused before anything is read, with a
message naming what to rename it to (`… is a module file, and so a name in
a use path, which is PascalCase: rename it to Name`). A `.idl` file given
on its own is held to the same rule (`a file of Idyll is a module, and a
module's name is PascalCase`).

Two files that would be one module path are refused (`… would both be the
module M; keep one`), among them `F.idl` beside `F.lidl`.

### 5.2.3 The root module

The **root** is `src/Main.idl` (a program) or `src/Lib.idl` (a library),
or the `.lidl` of either. A package has exactly one root: one with both is
refused (`a package has one root`), and one with neither is refused by the
compiler's loader. The root module's `main`, if it has one, is what
running the package runs; otherwise its body expression (§4.2), if it has
one.

The driver, and the bootstrap, also take a file whose stem is `Main`,
`Lib` or `Mod` in **any** directory `src/S₁/…/Sₙ/` to be the module
`S₁.….Sₙ` itself (so `src/Shapes/Mod.idl` is the module `Shapes`), and a
package with no `src/` to have its modules directly in *D*. The compiler's
own loader (`idyllic`, `pipeline::load_package`) takes neither: there
`src/Shapes/Mod.idl` is the module `Shapes.Mod` **[D-5.1]**.

### 5.2.4 The manifest

Of `Idyll.toml`, only these keys affect the language:

| Key | Meaning |
| --- | --- |
| `[package] name` | The package's name: the first segment of a `use` path that reaches its root from inside (§5.5.4). It must be a package name: PascalCase as a module name is (`… is not a package name: a package is written where a module is`), and not `Std` (`only the standard library is called Std`), unless the package is the repository's own standard library. Without a manifest, or without `name`, the package is named after its directory *D*. |
| `[dependencies] K = …` | A package this one depends on, by the name **`K`**: the first segment of a `use` path that reaches that package from this one, whatever the dependency calls itself. The value says where it comes from (`path`, `git`, …; the driver's). |
| `[features] f = [ … ]` | Features a build may turn on; a feature `f` turned on makes `@cfg(feature = "f")` hold (§13). |
| `[profile.P] cfg = …` | Flags that `@cfg` tests under profile `P` (§13). |

`version`, `[build]`, `[lint]`, `[workspace…]` and the rest of
`[profile.*]` do not affect what a program means. There is **no edition
key** and no language-version key: what a program means does not depend on
anything in the manifest but the keys above. Unknown sections and keys are
warned of and ignored.

A dependency's key is accepted by the driver if it is ASCII letters,
digits and `_`, starting with a letter or `_`. A key that does not start
with an upper-case letter can never be written in a `use` path (§4.4.13),
so such a dependency can be depended on but not reached **[D-5.2]**.

**Note.** The compiler driver also has a whole-package switch, `--linear`
(`idyllic`), under which every module is read as if it said `@linear`
(§4.3). The manifest has no key for it.

## 5.3 The module tree

### 5.3.1 Modules and their contents

Each module is one parsed `module` (§4.2). Its **top-level declarations**
are its data types (with their constructors), records (with their fields),
traits (with their methods and defaults), instances, effects (with their
operations), effect aliases, definitions, natives and derives
(`@derive_macro`, §5.5.9). A module has a body expression only if it is
the root module of its package. A root module whose only item is an
expression `let decls in e` (as a one-line REPL entry or a one-line file
is) is taken as the top-level declarations `decls` and the body `e`.

### 5.3.2 Modules inside a file

`module M where` and a block of items, written in the module with path
*p*, is a module with path *p*`.M`, exactly as if it were a file of its own
at that path; it may hold `module` blocks in turn. Its name may not be the
path of a module the package already has, from a file or another block
(`the package has a module A already`, §5.12). It has no body expression.

**Note.** A module block is a separate namespace like any module: it does
not see the names of the module it is written in, and they do not see its
names, except through `use` or a path. Being inside its parent does give
it the parent's private names' visibility (§5.9).

### 5.3.3 Parts (informative)

The modules of a package that import each other, directly or through
others, form a **part** (a strongly connected component of the import
graph); a build may check the parts one after another, each against those
it imports. In `Std`, every module is taken to import `Prelude`. Parts do
not change what a program means, except for the scope of a fixity
declaration (§4.9.2, [D-4.4]).

## 5.4 The prelude

The **prelude** is the module `Prelude` of the package `Std`
(`lib/Std/src/Prelude.idl`). Its public exports (§5.9) are in scope in
every module of every package, `Std`'s own modules included, with no
`use`.

The prelude **defines nothing**: it consists of `@pub use` declarations
only, each giving on a name defined in the module of `Std` it belongs to.
A conforming `Std` must keep it so: the prelude file must contain only
comments and `@pub use` items **[D-5.3]**. A module's own names, and the
names its `use`s bring, shadow the prelude's (§5.8).

For `Std` itself, the prelude is its own module `Prelude`; for any other
package, the `Prelude` of the dependency named `Std`. When neither exists
the prelude scope is empty. The prelude's own `use`s are resolved before
any other module's (§5.6.4).

**Note.** What the prelude gives today: `List`, `Maybe`, `Result` and
their constructors, `Pair`, the type `Nat` (without its constructors, which
are written `Nat.Z` and `Nat.S`, §5.5.5), `otherwise`, `|>` and `<|`, `>>` and `<<`, the operator traits
and their methods (`+`, `==`, `<`, …), `Display`/`display`,
`Debug`/`debug`, the numeric traits, the arrays, `Sequence`, the world's
effects (`Console`, `Fs`, `Process`, …) with their operations, `Ref`,
`Thread`, `Stm` and their operations, and the primitive helpers listed in
the file.

## 5.5 Scopes and what a name refers to

### 5.5.1 The scopes of a module

While the declarations of module *m* are renamed, the names in scope are
held in a stack of **scopes**, outermost first:

| Scope | Holds |
| --- | --- |
| **B**, builtins | the built-in types `Unit`, `Int`, `Bool`, `String`, `Char`, `Float`, `Float32`, `Int8`, `Int16`, `Int32`, `UInt8`, `UInt16`, `UInt32`, `UInt64`, `Grade`, `Effect`, `Div`; and the primitive operations on `Int` and `String` under their names `intAdd`, `intSub`, `intMul`, `intDiv`, `intMod`, `intLt`, `intEq`, `stringAppend`, and under `+`, `-`, `*`, `/`, `%`, `<`, `==`, `++` |
| **P**, prelude | the public exports of the prelude (§5.4) |
| **I_m**, imports | what *m*'s `use`s bring (§5.6) |
| **O_m**, own | *m*'s top-level declarations (§5.5.2) |
| **L₁ … Lₖ**, locals | binders inside declarations, innermost last |

`True`, `False` and `()` are literals (§4.5.13), not names. `and` and
`or` are keywords (§4.5.3).

### 5.5.2 What a module declares

The names bound in **O_m**, each with a fresh unique:

- each data type's, record's and trait's name (a type);
- each effect's name, and each of its **operations**, bare;
- each definition's name (from its equations, §5.10.2) and each native's;
- each record's **field projections**, under the dotted name `P.x` (never
  bare; §5.5.6), and each trait's **methods**, bare, and its defaults
  under unwritable names;
- each effect alias's name;
- each named instance's name; an unnamed instance gets an unwritable name;
- each derive (§5.5.9), under the derive namespace.

A data type's **constructors** are *not* bound in **O_m**: a constructor
lives **under its type** (§5.5.5). Neither are a codata type's
destructors (§5.5.6).

### 5.5.3 Resolving a name

The judgment **S ⊢ x ⇒ R** says that the unqualified name *x*, written
where the scope stack is *S*, refers to *R*, which is one unique *u* or a
set *U* of two or more (an **overload**, §5.7). Write *S(x)* for the
innermost scope of *S* that binds *x*, and *brought_m(x)* for the list of
uniques *m*'s `use`s have brought by the name *x* (§5.6), in order.

$$
\dfrac{S(x) = L_i \qquad L_i(x) = u}
      {S \vdash x \Rightarrow u}
\;\textsf{(N-Local)}
$$

$$
\dfrac{S(x) \in \{O_m, I_m\} \qquad U = \{O_m(x) \mid x \in O_m\} \cup \mathit{brought}_m(x) \qquad |U| = 1,\ U = \{u\}}
      {S \vdash x \Rightarrow u}
\;\textsf{(N-Module)}
$$

$$
\dfrac{S(x) \in \{O_m, I_m\} \qquad U = \{O_m(x) \mid x \in O_m\} \cup \mathit{brought}_m(x) \qquad |U| \ge 2}
      {S \vdash x \Rightarrow U}
\;\textsf{(N-Overload)}
$$

$$
\dfrac{S(x) = P \qquad P(x) = u}
      {S \vdash x \Rightarrow u}
\;\textsf{(N-Prelude)}
$$

$$
\dfrac{S(x) = B \qquad B(x) = u}
      {S \vdash x \Rightarrow u}
\;\textsf{(N-Builtin)}
$$

If no scope binds *x*, the name is refused: `Unbound` (`name not in
scope: x`), or, when *x* is the name of a constructor of a type in scope,
`BareConstructor`, whose message says to write `T.x` or `use T.*`
(§5.12).

Three refinements apply after the rules above:

1. **Types and their twin constructors.** When the unique found is a type
   whose constructor has the type's own name (`record Point` and its
   constructor `Point`, `Pair` and `Pair`), or that constructor, the name
   stands for the **type** where a type is being renamed (a signature, an
   annotation, a function type, a constructor's field, an implicit
   argument given by hand, the body of a definition whose type ends in a
   universe) and for the **constructor** everywhere else (a term, a
   pattern). Written with a path, it is whichever the path leads to:
   `Pair.Pair` the constructor, `Std.Tuple.Pair` the type.
2. **Type variables in types.** Where a type is being renamed, a name that
   resolves to a value bound by a pattern resolves instead to a type
   variable of that name bound further out, if there is one: in an
   alternative `Just m -> (\(acc : m) -> acc) m` of a definition whose
   signature quantifies over `m`, `acc : m` is the type variable.
3. **Effects in rows.** In a row (`! E`, `{E, F | r}`), an unqualified
   head name that resolves to a constructor is passed over for the next
   binding further out that is not a constructor, so that a constructor
   `Div` brought by `use Op.*` does not hide the effect `Div`.

### 5.5.4 Qualified names and paths

A **path** `p₁.….pₙ` (a `QUAL_UPPER` or `QUAL_LOWER` token, a `use`'s
path, a `` `M.f` ``) is resolved segment by segment. The judgment
**m ⊢ p₁.….pᵢ ↦ t** says the first *i* segments, written in module *m*,
lead to the **target** *t*: a module *M(k)*, a namespace *Ns(q)* (a
directory of modules with no module of its own, a step on the way to one),
or a name *Nm(u)*.

The **first segment**, tried in this order:

$$
\dfrac{\mathit{alias}_m(p_1) = k}
      {m \vdash p_1 \mapsto M(k)}
\;\textsf{(N-Path-Alias)}
$$

$$
\dfrac{\text{no alias } p_1 \qquad S \vdash p_1 \Rightarrow u \qquad \neg\,\mathit{namesake}(p_1, u)}
      {m \vdash p_1 \mapsto Nm(u)}
\;\textsf{(N-Path-Name)}
$$

where *namesake(p₁, u)* holds when the package has a module at path
`p₁` under the root, other than *m*, whose export `p₁` is *u* (as after
`use Matrix (Matrix)`); then the path is that module:

$$
\dfrac{\text{no alias } p_1 \qquad S \vdash p_1 \Rightarrow u \qquad \mathit{namesake}(p_1, u),\ \text{module } k \text{ at } [p_1]}
      {m \vdash p_1 \mapsto M(k)}
\;\textsf{(N-Path-Namesake)}
$$

$$
\dfrac{p_1 \text{ unbound} \qquad p_1 = \text{the package's name}}
      {m \vdash p_1 \mapsto M(\text{root})}
\;\textsf{(N-Path-Package)}
$$

$$
\dfrac{p_1 \text{ unbound, not the package's name} \qquad \text{a module (or a directory of modules) at } [p_1] \text{ under the root}}
      {m \vdash p_1 \mapsto M(k) \text{ (or } Ns([p_1]))}
\;\textsf{(N-Path-Child)}
$$

$$
\dfrac{\text{none of the above} \qquad p_1 \text{ is a dependency's key (§5.2.4)}}
      {m \vdash p_1 \mapsto M(\text{that package's root})}
\;\textsf{(N-Path-Dep)}
$$

Otherwise `UnknownPath` (`no module or type p₁`).

Each **later segment** *s* after a target *t*:

$$
\dfrac{m \vdash \vec p \mapsto Ns(q) \qquad \text{a module or directory at } q.s}
      {m \vdash \vec p.s \mapsto M(k) \text{ or } Ns(q.s)}
\;\textsf{(N-Step-Namespace)}
$$

$$
\dfrac{m \vdash \vec p \mapsto M(k) \qquad \text{a module (or directory) at } \mathit{path}(k).s \text{ in } k\text{'s package}}
      {m \vdash \vec p.s \mapsto M(k') \text{ (or } Ns)}
\;\textsf{(N-Step-Child)}
$$

$$
\dfrac{m \vdash \vec p \mapsto M(k) \qquad \text{no child } s \qquad \mathit{exports}_k(s) = (u, v) \qquad m \vdash \mathit{visible}(k, v)}
      {m \vdash \vec p.s \mapsto Nm(u)}
\;\textsf{(N-Step-Export)}
$$

(an export that is not visible is still taken, with the error
`NotVisible`, `s is private to M`);

$$
\dfrac{m \vdash \vec p \mapsto M(k) \qquad \text{no child, no export } s \qquad k \text{ exports, visibly, a type } T \text{ named as } k\text{'s last segment, with a constructor or field } s \text{ of unique } u}
      {m \vdash \vec p.s \mapsto Nm(u)}
\;\textsf{(N-Step-Namesake)}
$$

(a module is often named for the type it gives: `Options.width`, where
module `Options` gives `record Options = { width : Int }`, is the field);

$$
\dfrac{m \vdash \vec p \mapsto Nm(T) \qquad T \text{ is a type with a constructor (or codata destructor) } s \text{ of unique } u}
      {m \vdash \vec p.s \mapsto Nm(u)}
\;\textsf{(N-Step-Ctor)}
$$

$$
\dfrac{m \vdash \vec p \mapsto Nm(T) \qquad T \text{ a record with a field } s \text{ whose projection is } u}
      {m \vdash \vec p.s \mapsto Nm(u)}
\;\textsf{(N-Step-Field)}
$$

Otherwise: `NotInModule` (`M has no s`) after a module or namespace,
`NotAType` (`T has no constructors to bring`) after a name that is not a
type, `NoSuchConstructor` (`T has no constructor s`) after a type.

A path used as a **value or type** (a `QUAL_UPPER` or `QUAL_LOWER` in an
expression or pattern) must end at a name: one that ends at a module or
namespace is `ModuleNotValue` (`M is a module`). A path used by `use`
may end anywhere (§5.6).

### 5.5.5 Constructors live under their type

A data type's constructors are reached through the type, `Nat.Z`,
`App.Syntax.Expr.Lit` (N-Step-Ctor), in every module, **including the one
that declares the type**. They are in scope bare only where a `use T.*` or
`use T (K)` brings them (§5.6), which is why a single-file program writes
`use T.*` after declaring `T`. The prelude brings the constructors of
`List`, `Maybe` and `Result` bare.

### 5.5.6 Fields and destructors

A **record field** is reached:

- through the type, `P.x` (N-Step-Field), which is its projection, a
  function `(r : [0..1] P) -> A`;
- as `e.x` (§4.5.10): `x` is looked up among the records **whose type is
  in scope under its own name** and that have a field `x`; when none
  does, among the records (not traits' records) that some module visible
  from here exports; of several, each record's projection is a meaning,
  and the checker chooses by the type of `e` (§5.7). None: `no record in
  scope has the field x` (§5.12).
- in a record literal, pattern or update, `P { x = … }`, `{ e | x = … }`:
  the fields are those of `P` (resolved as a name, maybe with a path), or,
  for an update, of each record in scope with every field named.

A **codata destructor** `D` is reached through its type, `S.D`, or as
`e.D`, or as `.D` in a copattern or a `cocase` alternative: among the
codata types in scope (by the rule for fields) with a destructor `D`, the
first; the checker takes the one of the type observed. None: `no codata
type in scope has the destructor D`.

### 5.5.7 Names in patterns

In a pattern (§4.6):

- a `LOWER_IDENT` alone binds a variable, unless it resolves to a
  definition marked `@match_pattern` and is not bound by the same pattern
  first, when it is a reference to that definition;
- a pattern head (`C p q`) is resolved as a name (a constructor, or a
  `@match_pattern` definition), in term position (§5.5.3, twins);
- a dot pattern's expression `.e` sees every name the whole clause binds,
  to its right too.

All the names a clause's patterns bind are bound before any of its dot
patterns, annotations or right-hand side is renamed.

### 5.5.8 Names the renamer supplies

Some forms are read as names that are looked up only in the builtins' and
the prelude's scopes (**B**, **P**), whatever else is in scope by those
names:

| Form | Name |
| --- | --- |
| a tuple `(a, b)`, in a term, pattern or type | the prelude's `Pair` (the type in a type, the constructor elsewhere) |
| an interpolated string's `display` and `debug` | the prelude's `display`, `debug` |
| an interpolated string's joins | the primitive `++` (`stringAppend`) |
| what a derived instance compares with | the prelude's `==`, `<` |
| a numeric literal at a type of a program's own, a sequence literal | the prelude's `fromInt`, `fromFloat`, `fromList` (§11) |

`includeStr` is read as the embedding of a file (§13) only when **no**
binding named `includeStr` is in scope; a program's own `includeStr`
shadows it. `includeStr` applied to anything but a `STRING` literal, or not
applied, is `IncludeStrPath`.

`otherwise` is the prelude's (`True`). A binder named `otherwise` that
hides the prelude's, in any scope, draws a **warning**, `ShadowsOtherwise`
(a guard `| otherwise` in its scope tests that binder) **[D-5.4]**.

### 5.5.9 The derive namespace

A **derive** (a function marked `@derive_macro(D)`, §13) is bound under a
namespace of its own, so that `Reflect` may be both a trait and the derive
that writes its instances. `use M (D)` brings both the name `D` and the
derive `D` that `M` exports, of the two what may be seen; `use M.D`, with
nothing else of that name in `M`, brings the derive. A derive takes no
alias (`AliasForDerive`). `@derive(D)` and `@derive(P.D)` name a derive
from another package (§13).

## 5.6 `use`

### 5.6.1 The forms

Let the path of a `use` resolve (§5.5.4) to the target *t*. Write
*exports(k)* for what module *k* gives: each of its top-level declarations
(§5.5.2) with its visibility, and what it gives on with `@pub use`
(§5.6.3). A name is **brought** into *m*: added to **I_m** and to the list
*brought_m* of that name, and, if it names an effect, so are the effect's
operations.

| Form | *t* | Brings |
| --- | --- | --- |
| `use M` | a module *k* | every name of *exports(k)* visible from *m*, unqualified; constructors stay under their types |
| `use M.*` | a module *k* | the same as `use M` |
| `use M as C` | a module *k* | nothing unqualified; `C.x` reaches *k*'s `x` (`C` is an **alias**, N-Path-Alias) |
| `use M (a, T, (+))` | a module *k* | just those names, unqualified; each must be in *exports(k)* (`NotInModule`) and visible (`NotVisible`) |
| `use M as C (a)` | a module *k* | both: the alias, and the names listed |
| `use M.T`, `use T` | a type *T* | the type `T` by its last segment (`use T` alone, one segment, brings nothing new); its constructors stay `T.K` |
| `use M.T (K, L)`, `use T (K)` | a type *T* | those constructors, bare; each must be one (`NoSuchConstructor`) |
| `use M.T.*`, `use T.*` | a type *T* | every constructor of *T*, bare |
| `use M.x` (`x` upper-case, not a type) | a name | that name (an effect brings its operations) |
| `use M.D` | a derive | the derive `D` (§5.5.9) |

Refused: an alias for a type (`AliasForType`, `T is a type, and only a
module takes an alias`); `.*` or a list after a name that is not a type
(`NotAType`); a path that ends at a namespace with no module of its own
(`NotInModule`, `… has no module of its own`); `.*` with an alias or a
list (a parse error, §4.4.13); a lower-case last segment (a parse error).

A macro is imported by its name without the `!` (`use Pkg.M (twice)`), and
called with it (`twice!(…)`); see §13.

### 5.6.2 Scope of a `use`

What a `use` brings is for the module it is written in, all of it
(before and after the `use`): `use`s are resolved before the module's
declarations are renamed, and their position in the module does not
matter. The modules inside it (§5.3.2) and the modules that use it get
nothing from it, unless it is a `@pub use`.

A `use` of a name the module also declares does not clash: the two are an
overload (§5.7). Bringing one unique twice, by two `use`s, is bringing it
once.

### 5.6.3 `@pub use`

`@pub use …` brings what the plain `use` would, and also adds each name
brought to the module's *exports*, at visibility `@pub`, to be brought in
turn by whoever uses this module. `@pub(pkg) use` and `@pub(super) use`
are refused (`a use is given on with @pub, or not at all`). A name given
on is `@pub` whatever its own visibility, provided this module may see it:
this is how a library's root gathers its surface, `@pub use Syntax (Expr)`
of a `@pub(pkg) data Expr` making `Expr` visible to other packages. (Where
a listed name is both a name and a derive, the one given on publicly is
the one anyone may see, if either is.)

### 5.6.4 Order of resolution

The `use`s of all the modules of a package are resolved before any
declaration is renamed, and what they bring must not depend on the order
in which the modules are taken: a conforming implementation follows `@pub
use`s to a **fixed point**, so that a chain of them of any length, `A`
giving on what `B` gives on from `C`, brings to a module that uses `A` what
`C` declares. The prelude's own `use`s are resolved first, since what the
prelude gives is in scope in every module.

**Note.** The Rust renamer resolves the prelude's `use`s once, quietly,
and then every module's `use`s **twice**, in the order of the modules
(files, then the `module` blocks written in them), reporting only on the
second pass. A chain of `@pub use`s that runs against that order needs
more than two passes, and is refused (`A has no x`) when the same modules
written in another order are accepted **[D-5.5]**.

## 5.7 One name, several meanings

A module's own top-level names (**O_m**) and the names its `use`s bring
(**I_m**) are **one layer**. Two different things of one name in that
layer are not a clash: the name is **overloaded** (N-Overload), and which
it means is chosen by type wherever it is used (§11): a name by the type
wanted where it is used, a constructor in a pattern by the type of what it
is matched against; names whose choices depend on each other are chosen
together; a top-level definition settles its own names. If no meaning
fits, or more than one still does once the definition is checked, it is a
type error listing them all. A name written with its path (`Box.Just`,
`Std.Collections.Array.length`) is never overloaded.

The same holds for a field `e.x` or an update `{ e | x = … }` that more
than one record in scope has (§5.5.6), and for a destructor.

Overloading never arises from the other layers: a local name shadows
(§5.8), and the module's layer shadows the prelude. Defining one name
twice in one module is `Duplicate` (§5.10.2).

**Note.** Inside a function, two meanings that are both polymorphic are not
yet told apart by the checker (TUTORIAL, "One name, several meanings"):
write the name in full.

## 5.8 Shadowing

A binding in an inner scope hides every binding of the same name in the
scopes outside it (N-Local before N-Module before N-Prelude before
N-Builtin):

- a lambda's, pattern's, `let`'s, `where`'s, handler clause's or
  telescope's binder hides the module's names and the prelude's;
- a module's own name or a name it brings hides the prelude's and the
  builtins' (`map` of one's own is not an overload with any other `map`);
- the prelude hides the builtins (so `+` is the prelude's trait method,
  not the primitive `intAdd`).

Shadowing is never an error, with one warning: hiding the prelude's
`otherwise` (§5.5.8). Within one scope, binding a name twice is
`Duplicate` (§5.10).

Binders and what they scope over:

| Binder | Scope |
| --- | --- |
| a telescope's `(x : A) -> B` | the domains to its right and `B`; not `A` nor its own grade |
| a lambda's parameters | the annotations of the parameters to their right, and the body |
| an equation's patterns | the dot patterns and annotations of the whole clause, its result type, guards, `where` and right-hand side |
| a signature's implicit variables (§5.10.4) | the signature, and the definition's equations |
| a `case` alternative's pattern | its guards and right-hand side |
| a `let` block's declarations | each other (one recursive group), and the body |
| a `let`'s pattern binding | the lines after it, and the body; not the lines before it |
| a `where` clause | the right-hand side it is attached to (§4.4.2) |
| `let [x] = e in b` | `b`, not `e` |
| a handler clause's parameters | the annotations to their right, and its body |
| a module's top-level declarations | the whole module, in any order |

## 5.9 Visibility

### 5.9.1 The four levels

A top-level declaration's **visibility** says which modules other than its
own may see it:

| Written | Seen by |
| --- | --- |
| nothing | its own module, and the modules inside it |
| `@pub(super)` | and the subtree of its parent module |
| `@pub(pkg)` | and every module of its package |
| `@pub` | and every module of every package that depends on its package |

The attribute goes on a data type, record, trait, effect, signature (or
the first equation of a definition with no signature), effect alias,
instance or `use` (§4.3). A type's constructors and fields are exactly as
visible as the type; a trait's methods as the trait; an effect's
operations as the effect; a derived instance as its data type; a derive as
the function it runs.

### 5.9.2 The rule

The judgment **m ⊢ visible(o, v)** says that module *m* may see a
declaration of module *o* whose visibility is *v*. Write *pkg(k)* for the
package of module *k*, *path(k)* for its path, and *parent(q)* for *q*
without its last segment (the root's parent is the root).

$$
\dfrac{\mathit{pkg}(o) \ne \mathit{pkg}(m) \qquad v = \texttt{@pub}}
      {m \vdash \mathit{visible}(o, v)}
\;\textsf{(N-Vis-Dep)}
$$

$$
\dfrac{\mathit{pkg}(o) = \mathit{pkg}(m) \qquad \text{no module of the package mentions visibility}}
      {m \vdash \mathit{visible}(o, v)}
\;\textsf{(N-Vis-Unmarked)}
$$

$$
\dfrac{\mathit{pkg}(o) = \mathit{pkg}(m) \qquad v \in \{\texttt{@pub}, \texttt{@pub(pkg)}\}}
      {m \vdash \mathit{visible}(o, v)}
\;\textsf{(N-Vis-Pkg)}
$$

$$
\dfrac{\mathit{pkg}(o) = \mathit{pkg}(m) \qquad v = \texttt{@pub(super)} \qquad \mathit{parent}(\mathit{path}(o)) \text{ is a prefix of } \mathit{path}(m)}
      {m \vdash \mathit{visible}(o, v)}
\;\textsf{(N-Vis-Super)}
$$

$$
\dfrac{\mathit{pkg}(o) = \mathit{pkg}(m) \qquad \mathit{path}(o) \text{ is a prefix of } \mathit{path}(m)}
      {m \vdash \mathit{visible}(o, v)}
\;\textsf{(N-Vis-Own)}
$$

A package **mentions visibility** when any of its modules, or any module
written inside one of its files, has a declaration with a `@pub…`
attribute or a `@pub use`. **A package that never does has no
visibility at all** inside itself (N-Vis-Unmarked): every module sees all
of every other, which keeps small programs free of annotations. The moment
one declaration is marked, the rules apply to all of them. Another package
still sees only what is `@pub` (N-Vis-Dep), so a package that never marks
anything gives its dependents nothing.

Visibility is checked where a name of another module is reached: by a
`use` that lists it or brings everything (a `use M` brings only what is
visible, and never reports the rest), and by a path (N-Step-Export).
Seeing a name without visibility is `NotVisible` (`x is private to M`,
with the help to mark it `@pub(pkg)` or `@pub`).

**Note.** The root module's path is empty, so its private names are
visible in every module of the package (every path has the empty prefix),
and a child module's private names are **not** visible in the root. A
`module` block is inside the module it is written in for N-Vis-Own: it
sees that module's private names when reached by a path or a `use`.

## 5.10 Declarations in a scope

### 5.10.1 Groups

The top-level definitions of a module, and the declarations of one `let`
block or `where` clause (up to a pattern binding, §4.5.6), form one
**group**: every name the group defines is in scope in every declaration
of the group and in what the group scopes over. The renamer leaves each
group as one recursive group; §5.11 orders it.

Data types and effects are bound before any declaration is renamed, so a
data type may mention an effect declared after it, and the reverse.

### 5.10.2 Signatures and equations

The declarations of a group are paired as follows, reading them in order:

1. Equations of one name that **follow each other**, each with at least
   one pattern, are **one definition**. An equation with no pattern always
   starts a definition of its own, so `x = 1; x = 2` is two definitions of
   `x`, a `Duplicate`.
2. A signature `f : A` applies to the definition of `f` that starts after
   it. A signature for `f` written after a run of `f`'s equations ends that
   run: equations of `f` after it start a new definition.
3. A signature with no definition after it applies to the first definition
   of its name that has no signature of its own; a second signature for a
   definition that has one is `Duplicate`; a signature with no definition
   at all is `SignatureWithoutDefinition` (`the signature for f has no
   definition`).
4. Two signatures of one name waiting for their definitions are
   `Duplicate`.
5. Each definition binds its name in the group's scope; two definitions
   of one name in one group are `Duplicate` (`duplicate binding of f`).
6. `x : A = e` (an inline type, no parameters, one equation, no separate
   signature) is the signature `x : A` and the equation `x = e`; an inline
   type on an equation with parameters, or alongside a signature, is the
   result type of that equation (§4.4.2).

A definition of one equation whose patterns are all variables or `_` is a
function of its parameters (`f x y = e` is `f = \x y -> e`), and its
parameters may carry types and grades and open boxes (`(x : [2] A)`,
`[x]`). Any other definition (several equations, a constructor, literal,
`with`, guards or `impossible`) is a definition **by matching**, whose
patterns may not carry a type, a grade or `[x]`
(`PatternNeedsSimpleEquation`, §5.12).

### 5.10.3 Duplicate names

In one scope a name is bound once: two definitions, two signatures, two
constructors of one type, two data types or effects or operations of one
name in one module, or two binders of one name among one clause's patterns
(`f x x = …`, in one equation or one `case` alternative) are `Duplicate`.
A telescope's or a lambda's binders are not one scope but nested ones,
each in the scope of those before it: `(x : A) -> (x : B) -> C` and
`\x x -> e` are not duplicates, the later `x` hiding the earlier. (A data type and a definition of the same name
are a duplicate too.) `_` binds nothing and never clashes. A module's own
name and a name its `use`s bring are not a duplicate (§5.7); neither is a
local binder and an outer one (§5.8). A derive and a non-derive of one
name never clash (§5.5.9).

### 5.10.4 Implicit quantification

The lower-case names a **signature** mentions that are neither bound
inside it nor in scope where it is written are bound in front of it as
implicit arguments, in order of first appearance, their types left to the
checker: `append : Vec n a -> Vec m a -> Vec (n + m) a` is
`{n : _} -> {a : _} -> {m : _} -> …`. The names a signature binds
implicitly or with its leading implicit and `auto` binders scope over the
definition's equations (Granule's and Haskell's scoped type variables), and
those whose type is a universe, a function to one or left to the checker
are **type variables** for §5.5.3's second refinement.

Signatures quantify so wherever they stand (top-level, in `let` and
`where`, in traits), and so do the types of constructors and destructors
given in full (`data T : K where C : A`, `codata`), of effect operations
and of `@native`s: `Nil : Vec Z a` is `{a : _} -> Vec Z a`. An annotation
`e : A` does not.

## 5.11 Dependency order

### 5.11.1 Definitions

After renaming, each group (§5.10.1) is split into **strongly connected
components** of its "mentions" relation, and the components are put in an
order in which each comes after every component it mentions
(topologically; Tarjan's algorithm, `idyllic-scc`):

- *d* **mentions** *e* when *e*'s unique occurs anywhere in *d*'s
  signature or right-hand side; a use that is an overload (§5.7) mentions
  **every** meaning.
- A component of one definition that does not mention itself is
  **non-recursive**; any other component is **recursive**, and its
  definitions are mutually recursive.
- Every member of a recursive component must have a **signature** (a type
  error otherwise, `the recursive binding f needs a type signature`, §7).
  So `let x = x + 1` is a recursion, and refused, not a new `x`.
- **Hints first.** The `@hint` definitions, the instances (which are
  hints unless named), the traits' superclass projections, and the
  prelude's `fromInt`, `fromFloat` and `fromList`, are moved as far forward
  as the order allows: a search for an auto argument (§11) finds only what
  has been checked, and need not name what it finds. A definition that a
  search is found to need is put after the hint it needs, or in one
  recursive group with it.
- Every `let` nested anywhere (in a definition, a signature, a type or the
  body) is ordered the same way.

The order of the declarations in the source does not otherwise matter:
declarations may come in any order and refer to each other.

### 5.11.2 Data types

The data types of all the package's modules are put in an order in which
each comes after the types its parameters' kinds and its own kind mention
(`Fin : Nat -> Type` after `Nat`), and otherwise as they came: every kind
is declared before any constructor is checked, so constructors may mention
any type, their own included. A data type that mentions a **definition** (a
type alias, a type-level function, a trait's associated type) comes after
that definition's component, and every component that mentions the type
or one of its constructors after it. A data type and a definition that
need each other stay as they were, for the checker to report.

## 5.12 What the renamer refuses

Each refusal is a diagnostic at the place named. The categories are those
of the Rust renamer (`RenameError`); an implementation must refuse exactly
the programs these describe, but need not use these names or messages
**[D-5.6]**.

| Category | When | Message |
| --- | --- | --- |
| `Unbound` | a name no scope binds (§5.5.3) | `name not in scope: x` |
| `BareConstructor` | an unbound name that is a constructor of a type in scope | `name not in scope: K`; `a constructor lives under its type: T.K` |
| `Duplicate` | two bindings of one name in one scope (§5.10.3) | `duplicate binding of x` |
| `SignatureWithoutDefinition` | a signature with no equation (§5.10.2) | `the signature for f has no definition` |
| `PatternNeedsSimpleEquation` | a typed, graded or `[x]` pattern in a definition by matching | `this pattern is only allowed in a single equation of variables` |
| `UnknownPath` | a path's first segment is nothing (§5.5.4) | `no module or type P` |
| `NotInModule` | a later segment a module or namespace has not; a `use` of a namespace | `M has no x` |
| `NotAType` | `.*`, a list, or a constructor segment after a name that is no type | `P has no constructors to bring` |
| `NoSuchConstructor` | `T.K` or `use T (K)` where `T` has no `K` | `T has no constructor K` |
| `ModuleNotValue` | a path to a module used as a value or type | `M is a module` |
| `NotVisible` | a name of another module this one may not see (§5.9) | `x is private to M` |
| `AliasForType` | `use T as C` for a type | `T is a type, and only a module takes an alias` |
| `AliasForDerive` | `use M.D as C` for a derive | `… is a derive, and only a module takes an alias` |
| `DuplicateModule` | a `module` block whose path the package has (§5.3.2) | `the package has a module P already` |
| `Record` | a record built, matched, read or updated wrongly: `P is not a record`, `P has no field x`, `the field x is given twice`, `P is missing x, y` (a literal), `no record in scope has the field x`, `no codata type in scope has the destructor D` | as listed |
| `IncludeStrPath` | `includeStr` given anything but a string literal (§5.5.8) | `includeStr takes a path written out in full` |
| `IncludeStrUnreadable` | the file cannot be read, or is not a text file of at most 16 MiB (§13) | `cannot embed P: …` |
| `IncludeStrOutside` | the file is outside the repository (or package) of the module (§13) | `cannot embed P: it is outside R` |
| `ShadowsOtherwise` (**warning**) | a binder hiding the prelude's `otherwise` | `otherwise here hides the prelude's` |

What a `@derive(D)` names, and why it may name nothing (not in scope,
private, ambiguous, the package's own), is §13's.

## Sources

- `compiler/idyllic-rename/src/lib.rs`: `RenameError`, `rename_part`,
  `lifted`, `mentions_visibility`, `prelude_module`, `prelude_scope`,
  `enter`, `bind_program`, `export`, `visible`, `resolve_path`,
  `member_of_namesake`, `lookup`, `meanings`, `resolve_name`,
  `rename_row_entry`, `as_written`, `import`, `rename_use`, `use_derive`,
  `records_with`, `projection`, `destructor`, `include_str`, `rename_sig`,
  `rename_clause`, `bind_pattern`, `bind_datas`, `bind_decls`,
  `rename_def`, `scope_quantified`, `free_variables`.
- `compiler/idyllic-scc/src/lib.rs` (components, hints first, data order,
  `interleave`).
- `compiler/idyllic-typecheck/src/lib.rs` (recursive bindings need a
  signature).
- `compiler/idyllic-builtins/src/lib.rs` (`Builtin::ALL`, `Prim`).
- `compiler/idyllic/src/pipeline.rs` (`load_package`, `collect_modules`,
  `fixities`), `naming.rs`, `stdlib.rs` (`named`), `parts.rs`.
- `idyll-driver/src/package.rs` (`parse_manifest`, `discover_modules_io`,
  `ROOT_STEMS`, `is_package_name`, `is_dependency_name`,
  `check_directory_name`).
- `IdyllBoot/src/Rename.idl`, `Scc.idl`, `Hir.idl`, `Graph.idl` (the
  bootstrap's renamer, dependency pass and package graph).
- `lib/Std/src/Prelude.idl`; `docs/BOOT_PRELUDE.md`.
- `TUTORIAL.md`: Declarations, Modules and packages (A package, Modules
  are namespaces, `use`, One name, several meanings, Visibility),
  Dependencies, Syntax reference (Names, Reserved words).
- `docs/STYLE.md` (non-normative: `use` a path needed more than once,
  import a derive by its own name, PascalCase packages).
