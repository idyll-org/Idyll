# Idyll

The official implementation of the Idyll programming language.

## Install

**macOS, Linux and Android (Termux)**

```sh
curl -fsSL https://raw.githubusercontent.com/idyll-org/Idyllup/main/scripts/idyllup-init.sh | sh
```

**Windows** (in PowerShell or a command prompt)

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://raw.githubusercontent.com/idyll-org/Idyllup/main/scripts/idyllup-init.ps1 | iex"
```

Either command installs [idyllup](https://github.com/idyll-org/Idyllup), the
toolchain installer, and with it the latest Idyll and the runtimes it needs,
Glade and Silo. They go in `~/.idyll/bin` (`%USERPROFILE%\.idyll\bin` on
Windows), which is added to your `PATH`; open a new terminal afterwards. The
download is checked against the release's checksums before it is run.

```sh
idyllup update      # bring Idyll, its runtimes and idyllup up to date
idyllup uninstall   # remove them all, and the PATH entry
```

A release build (`idyll build --release`) also needs `clang`, 14 or newer,
which Silo compiles and links with and which is not installed for you: on
your `PATH`, or named by `SILO_CLANG`. The REPL and debug builds run on
Glade and don't.

[Getting started](#getting-started) has the rest, including how to build
Idyll from source.

Idyll is a dependently typed functional language with **graded types** and
**algebraic effects**. Types can mention values, and pattern matching refines
them. Every variable has a grade that says how many times it is used.
Effects are tracked in types as rows and handled by handlers. The syntax
looks like Haskell, or like Agda wherever something is dependent:

```idris
data Vec : Nat -> Type -> Type where
  Nil : Vec 0 a
  Cons : a -> Vec n a -> Vec (n + 1) a

use Vec.*

append : Vec n a -> Vec m a -> Vec (n + m) a
append Nil ys = ys
append (Cons x xs) ys = Cons x (append xs ys)
```

New to the language? Start with the [tutorial](TUTORIAL.md), which covers
the language as it works today. Where it is going is in the
[roadmap](ROADMAP.md).

## Goals

- **Dependent types**, in the Calculus of Constructions style, with
  universes, implicit arguments and dependent pattern matching.
- **Totality you can see**: a termination checker, and divergence as an
  effect, `Div`. A signature with no effects means the function always
  finishes.
- **Graded types**, after [Granule](https://granule-project.github.io): `a
  [r]` is an `a` usable `r` times. A binder that says nothing is
  unrestricted; linearity is asked for, by a grade or by `@linear` for a
  whole module. Values used at grade `0` are erased.
- **Algebraic effects** in direct style with effect rows, `a -> b ! e`, as
  in Koka. A handler's continuation is graded: an effect whose
  handlers resume at most once runs on the stack, and one marked `@many`
  can be resumed any number of times.
- **Syntax that stays Haskell-ish**: equations with signatures on their own
  line, layout with braces when you want them, `:` for types.
- **Two runtimes.** Idyll compiles to Cut, a textual IR, and programs run
  on Idyll's runtimes: [Glade](https://github.com/idyll-org/Glade), a
  bytecode VM and JIT for development, and
  [Silo](https://github.com/idyll-org/Silo), native code through LLVM for
  release.
- **A compiler written in Idyll**, `IdyllBoot/`, built by the Rust compiler and
  held to it pass by pass. A CEK machine on Idyll's core language is the
  reference both are checked against.
- **Interactive programming**: a REPL that type-checks and runs what you
  type, with a guided tour that grows with the language, and notebooks.
- **Fast builds**: packages compiled separately against each other's
  interfaces, and rebuilt only when they change.
- **Tooling**: a test runner, a formatter, a language
  server and editor support, and a debugger.

Further off: notation a program adds to the syntax, omniscient debugging, an
IDE with multiple views of the code, visual programming, and runtime
monitoring and reflection.

## Status

Idyll is early, and it works. The Rust implementation type-checks and runs
the whole tutorial, whose REPL examples are run as tests:
- dependent pattern matching with termination checking, views (`with`)
  and definitions a pattern may name (`@match_pattern`, docs/VIEWS.md);
- grades, including grade polymorphism and grades in types;
- effects and handlers, with `@many` operations;
- records, traits, codata, modules and packages;
- derives and macros written in Idyll: `use Scythe (Lexer)`, then
  `@derive(Lexer)`, or a call `syntax! { .. }`, runs an ordinary Idyll
  function from that package while compiling, and checks what it writes
  ([docs/ELAB.md](docs/ELAB.md), [docs/MACROS.md](docs/MACROS.md));
- a standard library (`lib/Std`), with threads, channels and transactions
  (`Std.Thread`, `Std.Stm`).

It lowers every program to Cut and runs it on Idyll's runtimes, each a
program of its own: `glade`, the bytecode VM, for the REPL and debug
builds, and `silo`, native code, for release builds. `idyll` looks for each
beside itself, then on `PATH` (`IDYLL_GLADE` and `IDYLL_SILO` name others).

The Rust implementation is the `idyll` you install: it builds, runs and
tests packages, and has the REPL and its tour, notebooks with a tactic mode
and a course on dependent types ([docs/NOTEBOOK.md](docs/NOTEBOOK.md)), a
formatter, a language server (`idyll lsp`, which the VS Code extension in
`editors/vscode` starts), and a debugger (`idyll dap`, VS Code's F5, run
by Glade's `glade dap`). Idyll's compiler is being written again in Idyll
(`IdyllBoot/`), held to the Rust one pass by pass, so that Idyll builds itself.
Every pass from tokens to Cut is written and agrees with the Rust one on the
test programs, and it builds and runs packages; it does not build itself
yet.

The language is written down in [spec/](spec/README.md), a draft
specification from characters to the runtimes, with small programs that
hold the compilers to it. Where the two disagree, it says so.

**What you can rely on.** A version is released once, under a tag that is
not moved, with the checksums of its files
([docs/RELEASING.md](docs/RELEASING.md)). A package's `Idyll.lock` pins what
it depends on. `idyll fmt` never changes what a program means.

**What you can't.** Nothing here promises that a program written for one
version compiles with the next: the language and `Std` are still changing.
Every release has builds for x86_64 Linux and Windows. The one for Apple
silicon can come a little later; those for Intel Macs, Linux on ARM and
Android are experimental and can be missing, and Android's has not been run
on a phone. The tutorial's
[What's missing](TUTORIAL.md#whats-missing) lists what the language lacks,
and the [roadmap](ROADMAP.md) what is still to come, phase by phase.

### Known gaps

A program that checks can still go wrong in these ways. Each has an entry,
with the ways to close it, in the specification's
[list of soundness holes](spec/DIVERGENCES.md#soundness-holes), but for the
first, which has none yet.

**A function that holds a linear value, and a handler that resumes twice.**
A linear value, such as a mutable array, is refused where an `@many`
operation may resume the rest of the computation twice. A function that
holds one isn't always: made outside a `handle`, or passed in at grade `1`,
it can be called after the operation, and each run of the rest then writes
to the same array. Until that is refused, make the array after the
operation.

**`@terminating` is a promise nobody checks.** A wrong one can prove
anything, and a program that relies on the proof can treat an `Int` as a
function:

```idris
data Void

@terminating
lie : () -> Void
lie u = lie u
```

**What a derive writes isn't checked to end.** An instance written by hand
whose method calls itself for ever is refused; the same instance written by
a derive is taken to end, as if it had `@terminating`.

**What fills in an implicit argument isn't counted.** An erased variable,
of grade `0`, can so be given for an argument that is used at run time,
where there is no value of it. Write the argument out, `f {y}`, and it is
counted.

**A handler that doesn't resume drops what it skips.** What a `handle`'s
body and its `return` clause use counts as used once, even where a clause
doesn't resume and they never finish, so a variable of grade `1` may go
unused there. It is never used twice.

**Matching at a variable grade.** A function for any grade `r` may match on
an argument of grade `r`. Used at `r = 0`, it matches on a value that was
erased, and its answer may be wrong.

**Numbers in types stop at 2^128.** A natural number is exact however large
it grows while a program runs, but in a type any two from 2^128 up are
taken to be equal.

## The repository

| Directory      | What it is                                                                          |
| -------------- | ----------------------------------------------------------------------------------- |
| `compiler/`    | The Rust compiler, `idyllic`, a crate per pass: lexer, layout, parser, renamer, type checker, the Cut lowering |
| `idyll-eval/`  | The reference interpreter the Rust compiler is tested against                       |
| `idyll-props/` | Property and snapshot tests of the compiler ([TESTING.md](docs/TESTING.md))         |
| `idyll-driver/`| `idyll`: the REPL, its tour, notebooks, the build system, the formatter, the language server |
| `IdyllBoot/`   | The compiler in Idyll, the bootstrap: every pass from tokens to Cut, and building packages, but not yet itself ([IdyllBoot/README.md](IdyllBoot/README.md)) |
| `lib/Std/`     | The standard library                                                                |
| `spec/`        | The specification of the language, its conformance programs, and where the compilers differ from it ([spec/README.md](spec/README.md)) |
| `cut-corpus/`  | Every runnable test program, as Cut, with its expected output                       |
| `examples/`, `bench/` | Example packages, each run with `idyll run` ([examples/README.md](examples/README.md)), and benchmarks |

## Getting started

Install Idyll with [idyllup](https://github.com/idyll-org/Idyllup), as
[Install](#install) says; it installs Glade and Silo too, since Idyll's
programs run on them. Then:

```sh
idyllup install stable       # the newest version
idyllup install nightly      # or the nightly build
idyllup install edge         # or master as of its last merge
idyllup default nightly      # switch to one that is installed
idyllup update               # move each default to the newest of its channel
```

`idyllup install` alone takes the newest build of the channel you follow:
`stable`, until you install or pick another. Before 0.1.0 there was no
version to follow, and idyllup followed the nightly builds instead;
`idyllup install stable` moves such an installation to the version.

Each build is a toolchain, named from its release:
`nightly-<day>-<commit>` or `stable-0.1.0-<day>-<commit>`.
`install` keeps the builds already there, side by side, and
`idyllup default <toolchain>` picks one; `update` replaces the default
with the newest build of its channel. When a build needs a newer Glade or
Silo than any installed, idyllup fetches one beside the others. Idyll's own
caches (compiled Std, fetched git dependencies) live in `~/.idyll`, or
`$IDYLL_HOME`, shared by every toolchain.

Then `idyll` opens its start screen, with a prompt to type at: `:tour` is
the guided tour. `idyll --plain` is the REPL alone, where `:help` lists what
it knows. `idyll new Hello` makes a package, and `idyll run`, `test`,
`build` (which checks it without running it), `add`, `clean`, `fmt` and
`lint` (docs/LINT.md) work in it. `idyll run File.idl` runs a file on its
own. `idyll help` says the rest.

Each release also has the formatter on its own, `idyll-fmt FILES...
[--check]`, for idyllup to install as a tool by itself. It is the same as
`idyll fmt`: the `idyll` executable, which acts as `idyll fmt` when started
as `idyll-fmt`. A copy or a hard link of `idyll` under that name works, but
a symbolic link does not, since the program is told the name of the file the
link points to.

**Stable, nightly and edge.** A stable build is a version, released once
under its tag (`v0.1.0`) by `.github/workflows/release.yml`, on the Glade and
Silo versions `release/requires.stable` pins. The nightly is `master`, built
daily when it has moved, under the tag `nightly` (`nightly.yml`). Edge is
`master` too, built each time it moves, under the tag `edge` (`edge.yml`),
tested on Glade's and Silo's edge builds. `idyll --version` says which:
`0.1.0 (day commit)`, `0.1.0-nightly (day commit)` or `0.1.0-edge (day
commit)`. docs/RELEASING.md says how a version is cut.

**On a phone.** The releases are built for Android too
(`aarch64-linux-android`), which is what Termux runs. It is experimental
until it has been run on a phone; docs/MOBILE.md says what works there now
and what is left.

**For a phone's app.** `idyll build --release --target <triple>` builds a
package for another system with Silo, as `silo build --target` does: for
Android (`aarch64-linux-android`, `x86_64-linux-android`, with the NDK in
`ANDROID_NDK_HOME`), for iOS on a Mac with Xcode (`aarch64-apple-ios`,
`aarch64-apple-ios-sim`, `x86_64-apple-ios`), or for another desktop. A
program becomes an executable; a package that exports functions to C
(`@export`) becomes a library of them, `libName.so` for Android and a static
`libName.a` for iOS, which an app carries. It goes in
`target/release/<triple>/`, and its path is printed on standard output.
An installed `silo` carries its runtime library for its own system only, so
for any other the build stops at "no Silo runtime library" until you build
one from a checkout of [Silo](https://github.com/idyll-org/Silo) at the
installed `silo`'s commit (`cargo build --release -p silo --target
<triple>`) and name it with `SILO_RUNTIME`; docs/MOBILE.md has the details.

**Working on it.** The Rust implementation, in `compiler/`, `idyll-eval/`
and `idyll-driver/`, needs a Rust toolchain; the `Makefile` at the root
builds and tests all three (`make test`), and running programs needs
`glade` and `silo` (`scripts/install.sh --runtimes-only` installs them).
`IdyllBoot/`, the compiler written in Idyll, is built by the Rust one;
[IdyllBoot/README.md](IdyllBoot/README.md) says how, and how it is checked.

**Paths and `use`.** In the Idyll code here (lib/Std, examples, bench,
bindings, tests), a module path written more than once in a file is brought
in with `use` rather than spelled out each time. Import the names, as in
`use Std.Console (println)`, when none of them is also a name of the file's
own; otherwise give the module a short name, as in
`use Std.Collections.Array as A` and then `A.all`, the short names the rest
of Std uses (`A` Array, `L` List, `V` Vector, `S` String, `C` Char, `I` Int,
`N` Nat, `R` Result). A name the file brings in and also defines is an
overload, chosen by type, so `all` inside `Std.Collections.Vector` calls
`A.all`, never a bare imported `all`. A path written once can stay as it is.

**Building from source.** `scripts/install.sh` builds the checkout it is in
and installs it in `~/.idyll/bin`: `idyll`, the driver, and `idyllic`, the
compiler, and beside them the runtimes, `glade` and `silo`, from their
nightly releases (or built with cargo where none is built for your system).
You need a Rust toolchain, and clang for Silo to link with. It runs on
macOS, Linux, and Windows from Git Bash.

```sh
git clone https://github.com/idyll-org/Idyll && cd Idyll
scripts/install.sh                     # build and install this checkout
scripts/install.sh --with-extension    # ...and the VS Code extension
scripts/install.sh --version <tag>     # fetch that tag into ~/.idyll/src and build it
scripts/install.sh --local <path>      # build the checkout at <path> instead
scripts/install.sh --no-modify-path    # leave shell profiles and PATH alone
scripts/install.sh --runtimes-only     # install only glade and silo
scripts/install.sh --no-runtimes       # install only idyll and idyllic
scripts/install.sh --uninstall
```

The `PATH` is edited as idyllup edits it: `~/.idyll/env` adds
`~/.idyll/bin`, and each shell profile that exists (`~/.profile`,
`~/.bashrc`, `~/.zshrc`, `~/.bash_profile`) gets a line that sources it, under
a marker comment, so running the script again adds nothing. On Windows the
directory also joins the user `PATH` in the registry, which terminals other
than Git Bash read. `--uninstall` removes the binaries and undoes both
edits; the rest of `~/.idyll` (shared git checkouts, the compiled Std cache)
stays.

`IDYLL_HOME` overrides the install directory, and cargo builds into
`CARGO_TARGET_DIR` when it is set.

## Style

Idyll code here and in the other idyll-org repositories is written as
[docs/STYLE.md](docs/STYLE.md) says: what `idyll fmt` sets out, and the
rules the formatter can't decide for you. CI fails on any `.idl` file
`idyll fmt` would change.

## AI disclosure

Idyll is written with AI coding agents: Anthropic's Claude, through Claude Code.
Most of the code, the tests, the documentation and the commit messages in this
repository were written by an agent, under the direction of the project's
author, who decides the design and what goes in. Read it, and rely on it, with
that in mind.

## License

BSD 3-Clause; see [LICENSE](LICENSE).
