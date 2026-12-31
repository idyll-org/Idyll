# Building units: `make!`

`make!` declares a build over **compilation units**. It decides which units to
compile and when; what happens inside a unit is the compiler's business.

```idris
use Lingua (make)
use Lingua.Make (Building, Given)

compileUnit : Given Interface -> Result String Interface ! Building
compileUnit u = …

make! {
  pub Build "miniml"
  | sources = ".ml"
  | manifest = "Unit"
  | compile = compileUnit
}
```

This writes `buildBuild root`, which builds the unit at `root` and every unit
it depends on, prints how each went, and answers whether all of them built. It
also writes `givenBuild root dir`: what the unit at `dir` was compiled from in
the last build, for a tool that wants to ask the compiler about a unit again.
`givenBuild` is written for any interface type, so its caller says which:
`(givenBuild root dir : Result String (Given Interface))`.

Every function a build is given -- the compiler, the link, a manifest's
reader -- runs in `Building`, the runtime's effects and `Files` (see [What the
compiler is given](#what-the-compiler-is-given)), and says so in its
signature. A unit may be compiled on a thread of its own, and a thread does
only what the runtime answers, so a compiler performs no effect it handles
itself outside its own body. `examples/Build` declares three builds and
tests each.

## Settings

| setting        | required | what it is                                                               |
| -------------- | -------- | ------------------------------------------------------------------------ |
| `sources`      | yes      | the ending of a unit's source files, `".ml"`                             |
| `manifest`     | yes      | the file that makes a directory a unit, `"Unit"`                         |
| `compile`      | yes, but see `parts` | the compiler: a function of a `Given i` answering `Result String i` |
| `parallel`     | no       | `false` to compile one unit after another; a build is parallel otherwise |
| `options { … }`| no       | what the build can be told; see [Options and profiles](#options-and-profiles) |
| `profile n { … }` | no    | a named set of options                                                   |
| `overrides`    | no       | a unit's own options, read from its manifest                             |
| `pinned`       | no       | a unit's own options that nothing overrides, the command line included   |
| `dependencies` | no       | how to read a manifest, for one that is more than a list of paths        |
| `files`        | no       | where a unit's sources are, when not beside the manifest                 |
| `link`         | no       | how the program is put together once every unit is built                 |
| `parts`        | no       | how a unit's sources import each other, to compile it a part at a time; see [Parts of a unit](#parts-of-a-unit) |
| `compilePart`  | with `parts` | the compiler of one part: a function of a `Part i p` answering `Result String p` |
| `assemble`     | with `parts` | a unit's interface, of its parts': a function of a `Given i` and the parts' interfaces, answering `Result String i` |
| `salt`         | no       | what the language says of its compiler: a function of nothing answering a `String`; see [When a unit is compiled](#when-a-unit-is-compiled) |
| `lock`         | no       | the lock file, beside the root unit's manifest, for a build that fetches what it depends on; see [Dependencies fetched](#dependencies-fetched) |
| `cache`        | with `lock` | where what is fetched is kept, `"~/.idyll/git"`; `~/.<language>/git` by default |
| `cacheEnv`     | with `lock` | a variable that, when set, moves the cache under it: `$IDYLL_HOME/git` |

Every build also has a form for several roots in one place, `build<Name>In`;
see [Several roots in one home](#several-roots-in-one-home).

A setting the build does not have, a missing required one, or a `parallel` that
is neither `true` nor `false` is an error where it was written.

By default a manifest is a list of paths, one unit per line, relative to the
unit's own directory; blank lines and lines starting with `#` are skipped.
`dependencies` replaces that with a function of the root unit, the unit's
directory and the manifest's text, answering `Result String (Vector String)`
in `Runtime`. `files` is a function of a unit's directory answering its
sources' paths, `Vector String ! Runtime`.

## What the compiler is given

`compile` takes a `Lingua.Make.Given i`, where `i` is the unit's interface
type:

| function        | answers                                                    |
| --------------- | ---------------------------------------------------------- |
| `unitDir u`     | the unit's directory                                       |
| `unitSources u` | its sources, each a path and its text                      |
| `unitImports u` | the interface of each unit it depends on, by directory     |
| `unitOut u`     | a directory of its own to write into, under `target/units` |

It answers `Ok interface` or `Err report`. The interface type is
`Lingua.Data.Reflect`, so that it can be kept between runs as a `Datum`
(written as JSON); a type gives its own instance. It holds data alone: no
function, `Ref` or mutable array, since it goes from the thread that compiled
it to the threads that read it.

Idyll has no compact regions, so an interface is held as the value it is:
each thread a unit is handed to gets its own copy of it, which answers the
same. An interface's fingerprint is the hash of what it is written down as.

The compiler reads and writes through `Lingua.Make.Files`, the file system's
operations under names of their own:

| operation | the prelude's |
| --------- | ------------- |
| `readFile p` | `readToString p` |
| `writeFile p text`, `appendFile p text` | `writeString`, `appendString` |
| `deleteFile p`, `deleteDir p`, `deleteDirAll p` | `removeFile`, `removeDir`, `removeDirAll` |
| `makeDir p`, `makeDirAll p` | `createDir`, `createDirAll` |
| `moveFile a b`, `copyFile a b` | `rename`, `copy` |
| `listFiles p` | `readDir` |
| `fileExists p`, `isFileAt p`, `isDirAt p` | `exists`, `isFile`, `isDir` |

The build answers them so that the compiler can read its unit's sources and
its own output directory, and write only in that directory. Anything else
fails with `… is not an input of this unit`, so a read the build did not know
about is an error rather than a stale answer. `fileExists`, `isFileAt` and
`isDirAt` have no way to fail, so what it may not read is simply not there to
them. The prelude's `Fs`, asked directly, is refused whatever it asks for,
and whether a thing is there is no. (The prelude's operations take their
paths linearly, so a handler of them can say a path in a refusal but cannot
both look at it and pass the operation on: hence an effect of the build's
own.) `files` and `dependencies` are not held to this: they say what the
units are, and run before any compiler does, in `Runtime`.

## Linking

A language whose program is more than its units' interfaces -- one a back end
that is another program makes, from what every unit wrote -- says how it is put
together: `| link = linkProgram`, a function of a `Lingua.Make.Linking i`
answering `Result String ()`:

| function      | answers                                                                     |
| ------------- | --------------------------------------------------------------------------- |
| `linkRoot l`  | the root unit's directory                                                   |
| `linkUnits l` | every unit in dependency order: its directory, interface and `unitOut`      |
| `linkOut l`   | a directory of the link's own to write into, `target/link` (`linkDir root`) |

The link runs once every unit is built, and the build says `Linked`. It runs
again only if a unit was compiled from something else than it was the last time
the link ran -- its sources, or an interface it was compiled against -- or what
it wrote is gone; otherwise the build says `Fresh link` and what is in
`target/link` is still the program, so what an outside back end made is not
made again. A link that answers `Err report` fails the build, and runs again
the next time.

It runs under a handler for `Fs` that lets it read what any unit wrote and its
own directory, and write only in its own, as a compiler is held to its unit.
`copyFile` goes from what it may read to its own directory, and keeps what a read
and a write would not, the bit that makes a file executable. A unit's compiler
writes what the link needs -- an object file, say -- into `unitOut`.

## When a unit is compiled

A unit is compiled again only if its sources, or an interface it was compiled
against, are not what they were. A change that leaves a unit's interface as it
was compiles that unit and nothing that depends on it.

What was built is kept under `target/`:

- `lingua-build.json` holds fingerprints only: for each unit, of its sources,
  of each interface it was compiled against, and of its own interface. It is
  small, and every build reads it.
- `interfaces/<unit>.json` holds one unit's interface, written on a thread of
  its own after the unit's answer has gone to the units waiting for it: they
  need the interface, not the file. The thread that compiled the unit has
  ended by then, and what it held with it. The build is not done until every
  such file is written, and a unit whose interface could not be written
  counts as failed.

Whether a unit is up to date is decided from fingerprints alone. An interface
is read back only when something needs it: a unit that depends on it and is
being compiled again, or the link step when it reruns. A build in which
nothing was compiled reads no interface and writes nothing. An interface file
that has gone missing makes its unit compile again.

A build kept by a different compiler binary, or by an older layout of these
files, is not trusted: every unit is compiled once more, and so is every part.

**A compiler that changed.** What a build keeps is the compiler's as much as
the sources', so a build by another compiler starts again. It knows the
compiler by the program that is running: the executable of the process, its
length and when it was written (`currentExe` and `metadata`). A driver that knows its compiler better --
or a test that plays another one -- names it in the environment variable
`LINGUA_COMPILER`, which is then what the build knows the compiler by. A compiler run by a runtime --
Glade running its bytecode -- is that runtime to this test, and stays the
same however its sources change, so a fixed compiler would go on using what
the broken one built. `| salt = saltOf` says what does change: `saltOf ()` is a `String`
asked once per build, such as the compiler's own build id or a hash of its
prelude. Folded into what each unit and each part is compiled from, a
different salt compiles everything again and links it. A build with no salt,
or an empty one, is unaffected.

## Parts of a unit

A language whose sources import each other cannot check a unit's sources in
any order. What imports nothing of the rest comes first, and sources that
import each other in a circle are checked together. Those groups are the
strongly connected components of the import graph inside the unit, and
`make!` can compile a unit one group at a time:

```idris
make! {
  Parted "miniml"
  | sources = ".ml"
  | manifest = "Unit"
  | parts = importsIn
  | compilePart = compiledPart
  | assemble = assembledParts
}
```

| setting       | type                                         | does                                               |
| ------------- | -------------------------------------------- | -------------------------------------------------- |
| `parts`       | `Vector (String, String) -> Vector (String, Vector String) ! Building` | each source (path, text) and the paths of the sources of the unit it imports |
| `compilePart` | `Part i p -> Result String p ! Building`     | compiles one part                                  |
| `assemble`    | `Given i -> Vector p -> Result String i ! Building` | the unit's interface, from its parts' in the order they were compiled |

With `parts`, `compile` is not needed. Which file a module is, and what its
imports are, is the language's business: `parts` answers paths. A path a
source imports that is not one of the unit's sources is left out.

A `Lingua.Make.Part i p` is what one part is compiled from:

| function            | answers                                                        |
| ------------------- | -------------------------------------------------------------- |
| `partDir x`         | the unit's directory                                           |
| `partSources x`     | the part's sources, each a path and its text                   |
| `partImports x`     | the interface of each part it imports, by that part's name     |
| `partUnitImports x` | the interfaces of the units the unit depends on, as `unitImports` |
| `partOut x`         | the unit's own directory to write into, `unitOut`              |
| `partUnitPaths x`   | the paths of every source of the unit, sorted: a part's place among them, for naming its things apart from the other parts' |

With options, `compilePart` and `assemble` are given them first, as `compile`
is. A part's interface type `p` is `Reflect`, as a unit's is, and a
unit's interface type `i` is `Std.Hash.Hash` too: a part is compiled
against the hash of each interface its unit imports.

**What is compiled when.** A unit is compiled again when its sources or an
interface it reads changed, as always. Then, inside it:

- a part is compiled again only if its sources, the interface of a part it
  imports, or the unit's set of sources are not what they were, so an edit that leaves a part's interface
  as it was compiles nothing that imports it;
- parts that do not import each other are compiled at once, each on a thread
  held to the unit as the unit's compiler is, unless the build says
  `parallel = false`;
- a part that fails blocks the parts that import it, and the unit fails with
  what its compiler said.

A part is compiled against every unit its unit depends on, so when one of
their interfaces changes, every part of the unit is compiled again, whether
or not its own sources changed.

What a part was compiled from, and its interface, are kept in the unit's own
directory, under `parts/`. A part's name is made from its sources' paths, so
the same sources are the same part from one build to the next, and what is
kept of a part no longer in the unit is removed. `assemble` runs whenever the
unit is compiled, with every part's interface, compiled or kept.

`examples/Build` has `Parted`, whose sources say what they import with a
word `use:path`, and a test of it.

## Dependencies fetched

A build that says `lock` may depend on units in git repositories. Its
`dependencies` answers `Result String (Vector Dep)`, each one a `Lingua.Make.Dep`:

```idris
data Dep = Path String | Git String String GitRef   -- a directory; a name, a url and a reference
data GitRef = Default | Branch String | Tag String | Rev String | Release Req
```

`Path` is a directory beside the unit, as a plain manifest's lines are. `Git`
is fetched into the cache and stands for the directory it was checked out in.
`Release` takes the newest tag `v1.2.3` the requirement allows, Cargo's way:
`1.2.0` takes anything from it to `2.0.0`, `0.3.0` up to `0.4.0`, and a
pre-release only when asked for. Two units asking for releases of one
repository with the same breaking digit get the same one. `reqOf "1.2.0"`
reads a requirement.

```idris
make! {
  Idyll "idyll"
  | sources = ".idl"
  | manifest = "Idyll.toml"
  | compile = compileUnit
  | dependencies = depsOf
  | lock = "Idyll.lock"
  | cache = "~/.idyll/git"
  | cacheEnv = "IDYLL_HOME"
}
```

What each repository resolved to, its commit and tree, is written to the lock
file, and the next build uses that and nothing newer. The lock file is the
format `idyll-driver` writes, `version = 1` and a `[[package]]` for each
repository: written only when it would change, and with what no unit depends
on any more left out. A tag that has moved since it was locked is refused
rather than followed.

Such a build writes three more things beside `build<Name>` and `given<Name>`:

| function | what it is |
| -------- | ---------- |
| `build<Name> root` | the build, fetching what it must and keeping the lock file |
| `build<Name>With offline locked root` | the same, `offline` -- only what the cache holds, and an error saying what would have had to be fetched -- or `locked`: an error rather than a change to the lock file, which is what CI wants |
| `update<Name> root names dryRun` | the dependencies brought to the newest their manifests take -- those in `names`, or every one when it is empty -- each that moved said, and the lock file written unless `dryRun` |

A build with options takes its profile and settings after the flags:
`build<Name>With offline locked profile set root`. `given<Name>` reads with
the cache alone.

The cache has a bare clone of each repository under `db/` and each commit
checked out once under `checkouts/`, both named for the url. Git runs with no
terminal prompt and with `ext::` urls turned off, and a url that would be read
as an option is refused.

Lingua's own tests make repositories on the spot and lock,
update and resolve them offline (`src/TestsResolve.idl`). `examples/Build`
declares a build with a `lock` (`Locked`), which is built and its options
tested, but not run against a repository.

## Several roots in one home

`build<Name> root` has `root` do four jobs: it is the unit built, where
`target/` is, where the lock file is, and the one thing linked. A workspace
needs them apart. Its root is often no unit at all, and making a unit that
depends on every member goes wrong as soon as the root is a package a member
depends on, which is a circle.

```idris
buildUnitsIn home roots
```

(`roots` is a `Vector String`.)

With a `lock` it takes the flags first, and with options the profile and
settings after them, as `build<Name>With` does:
`build<Name>In offline locked profile set home roots`.

`home` is where `target/` and the lock file are, and it need not be a unit: its
manifest is read only if `roots` names it. `roots` are the units to build. What
a workspace is -- its member patterns, `-p`, `default-members` -- is the
language's, and `make!` hears only these two.

- **One graph.** Every unit the roots reach is built once, whichever reaches
  it, into `home`'s `target/`. A root may depend on another, or on `home`.
- **A link for each root.** It gets that root's `linkRoot`, that root's
  options, the units that root reaches and no others, and a directory of its
  own, `linkDirOf home profile root` (`target/<profile>/link/<name>`, named as
  units are: a path with its `/` as `_`, and with a hash after it when a part
  has a `_` of its own, so that `a_b/c` and `a/b_c` stay two). Each is fresh or
  not by itself, so a change only one root reaches
  links only that root. Links run one after another. A build says
  `Fresh link <root>`, as it says `Linked <root>`.
- **A root that fails** stops its own link. The others are linked, and the
  build answers `False`. The next build links only what it did not.
- **`home` is the root a language is told of.** `dependencies`, `overrides` and
  `pinned` get `home` as their `root`, so that they can read the workspace's
  manifest there.
- **The roots may be some of what is kept there.** `-p NAME` is a build with
  fewer `roots`, so a build in a home takes nothing away: going from one root
  to another compiles nothing twice, a build only adds to the lock file, and
  what no root reaches any more stays under `target/` until something clears
  it. A unit that is kept is checked as ever when it is next reached, so what
  changed while it was not built is compiled then.
- **`update<Name>In home roots names dryRun`** is told every root the lock file
  covers. It is what drops from the lock file what nothing wants any more, so
  `roots` should be all of them, not the ones picked by `-p`.
- **No roots** is an error, for a build and an update alike, and the lock file
  is left as it was: a member pattern that matches nothing should not look
  like a build that worked, or empty the lock file.
- **`given<Name>In home roots dir`** reads what a unit was compiled from, as
  `given<Name>` does.

`build<Name> root` builds units the same way and keeps its link in
`target/link` itself, but it takes away what its root does not reach. So a
place is built one way or the other: a `build<Name>` at a home clears what the
other roots kept there, and they are compiled again.

`linkDir`, `linkDirIn` and `linkDirOf` say where a link writes, so a driver can
find what it made without being told.

`examples/Build` builds two roots that share a unit with `buildToyIn`, and
then one of them, compiling nothing again.

## Scheduling

**Parallel is the default.** Each unit runs on a thread of its own and is
started **as soon as the units it depends on are done**. It waits for those and
for no others.

That is finer than building in rounds. Take four units:

```text
a ──▶ b ──▶ d
a ──▶ c
```

In rounds, `d` would wait for the whole second round, `b` and `c`. Here `d`
starts the moment `b` finishes, even if `c` is still compiling. A slow unit
holds up only what needs it.

Each thread reports on a channel when its unit is done, and each report starts
whatever it was the last thing in the way of.

**`| parallel = false`** compiles the units one after another, in an order that
has each after the units it depends on. Such a build has no thread in it.

This is the opposite default from the compiler's own queries, which are
sequential unless the compiler asks for threads (see [drivers.md](drivers.md)).
The reasoning: a compiler may be used with no build system at all, and when
there is one, units are the natural place to divide the work.

Because the build already runs units at once, the usual choice inside a unit
is a plain `batchSession ()`:

```idris
compiling : Given Interface -> Result String Interface ! Building
compiling u =
  let
    db = batchSession ()
    a = setSessionImports db 0 (V.concatMap (\(i : (String, Interface)) -> exports (snd i)) (unitImports u))
  in …
```

## Options and profiles

A build may say what it can be told. Each option has a name, a type, what it
is by default and a line of help; a profile is a named set of them.

```idris
make! {
  pub Units "idyll"
  | sources = ".idl"
  | manifest = "Idyll.toml"
  | compile = compileUnit
  | link = linkProgram
  | options {
      opt : O0 | O1 | O2 | O3 = O1                 "how hard to optimise"
      strict : Bool = False                        "a match must be exhaustive"
      flags : [String] = Std.Collections.Vector.empty "what `@cfg` holds of"
      entry : Maybe String = Nothing               "a value run in place of main"
      runtime : Glade | Silo = Glade               "what the program runs on"     for link
      threads : Maybe Int = Nothing                "threads the program runs on"  for nothing
    }
  | profile debug { }
  | profile release { opt = O2, strict = True }
  | overrides = profileOf
}
```

**Types.** `Bool`, `Int`, `String`, `Maybe Int`, `Maybe String`, `[String]`,
or a choice written in place as names with `|` between. A choice becomes a
data type named for the build and the option: `UnitsOpt` with `UnitsOpt.O0`
and the rest.

**Defaults** are ordinary Idyll expressions of the option's type, so one may
come from code: `os : String = hostOs ()`. A choice's name is written bare.
A `[String]` option is a `Vector String`. The default is the caller's own
tokens, passed through where they were written, so an error in one is said
there.

**What an option is for.** Unmarked, compiling depends on it. `for link`
means only the link does; `for nothing` means neither, such as how many
threads the built program runs on.

### What is written

For a build `Units`:

| name                  | what it is                                                     |
| --------------------- | -------------------------------------------------------------- |
| `UnitsOptions`        | a record with a field per option                               |
| `unitsDefaults ()`    | each option at its default                                     |
| `unitsProfiles`       | the profiles' names                                            |
| `unitsProfile name`   | a profile's options, or `Nothing`                              |
| `unitsSet o name text`| `o` with one option set from a text, or what is wrong          |
| `unitsWith o pairs`   | the same for several `(name, text)` pairs in turn              |
| `unitsOptionHelp`     | each option's name, what it may be, and its help               |
| `buildUnits profile pairs root` | the build                                            |
| `givenUnits profile root dir`   | what a unit was compiled from, as that profile       |

A text sets an option the way a command line or a manifest would give it:
`true`/`false` for a `Bool`, a number, a choice's name, `none` for a `Maybe`,
and texts with commas between for a `[String]`. What is wrong is said:

```text
`opt` is one of O0, O1, O2, O3, not `fast`
idyll has no option `speed`: it has `opt`, `strict`, `flags`, …
```

A choice's type has `Debug` and `PartialEq`, and what compiling and linking
depend on is a hash of each option they depend on (a choice's by its
`debug` text).

### What the compiler is handed

With options, `compile` and `link` take them first, as the typed record:

```idris
compileUnit : UnitsOptions -> Given Interface -> Result String Interface ! Building
compileUnit o u = …

linkProgram : UnitsOptions -> Linking Interface -> Result String () ! Building
linkProgram o l = …
```

An option is read by its field, `o.opt`.

### Layers

A unit's options are worked out in this order, each over the one before:

1. the defaults in the declaration;
2. the profile the build was asked for;
3. `overrides`, if the build has one: a function of the root unit, the unit's
   directory, its manifest's text and the profile's name, answering
   `(name, text)` pairs (`Vector (String, String)`). This is where a language reads its own manifest's
   profile section, and it is per unit: a standard library can be compiled
   the same way under every profile, so that one compile of it serves them
   all;
4. the pairs `buildUnits` was given, which is the command line's place;
5. `pinned`, if the build has one: the same kind of function as `overrides`,
   applied last. What it sets for a unit holds whatever the build was told,
   so a unit that must always be compiled one way is.

A build with options and no `profile` has one, `debug`: the defaults.

### What a change rebuilds

A unit's options are part of what it is compiled from. Its fingerprint takes
in the options compiling depends on, as that unit has them, so:

- changing a compile option recompiles the units whose own value of it
  changed, and through their interfaces whatever depends on them;
- changing a `for link` option reruns the link and compiles nothing;
- changing a `for nothing` option does nothing.

### Where a profile's build is kept

Each profile has a directory of its own, `target/<profile>/`, holding its
`lingua-build.json`, `interfaces/`, `units/` and `link/`. A build as one
profile leaves another's where it was, so going from debug to release and
back compiles nothing the second time. A build with no options keeps
everything directly under `target/`, as before.

### On the command line

`make!` writes no flags of its own. A compiler's `cli!` declares what it
likes, for instance `--profile`, `-O` and a repeated `--set name=value`, and
hands the profile's name and the pairs to `buildUnits`.

## Why the build is not a query database

The build has its own graph and is not declared with `database!`. A query may
perform nothing but `Fetch`, and a compiler inside a unit may want threads, a
cache of its own and files to write. Keeping the two apart lets each have the
default that suits it.

## What it prints

One line per unit, in the order they finish, then a summary:

```text
   Compiled lib
   Fresh util
   Failed app
<the compiler's report>
   Blocked tool: app did not build
miniml: 1 compiled, 1 up to date, 2 failed
```

| line       | meaning                                      |
| ---------- | -------------------------------------------- |
| `Compiled` | the unit was compiled                        |
| `Fresh`    | nothing it was compiled from changed         |
| `Failed`   | `compile` answered `Err`; its report follows |
| `Blocked`  | a unit it depends on did not build           |

`buildBuild` answers `True` when nothing failed or was blocked. A unit that is
not one (no manifest), or units that depend on each other in a circle, stop the
build before anything is compiled, with an `error:` line.
