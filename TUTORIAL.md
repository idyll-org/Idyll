# Idyll Tutorial

Idyll is a functional language with a syntax close to Haskell's. Three
things set it apart:

- **Dependent types.** A type can mention values, so it can say how long a
  vector is or that an index is inside an array, and the checker works with
  what it says.
- **Grades.** Every variable has a grade, how many times it is used, in the
  style of [Granule](https://granule-project.github.io): any number of times
  unless its type says otherwise, or exactly once (**linear**) for something
  like a mutable array.
- **Effects.** What a function does besides give a result (print, read a
  file, perhaps never finish) is in its type, and a program can declare and
  handle effects of its own.

Around these are data types, records and traits, modules and packages, a
standard library, and one command, `idyll`, that builds, runs, tests and
formats programs. They run on a bytecode VM while you work on them, and
compile to native code for a release.

This tutorial covers the language **as it works today**. Its examples are
entries at the REPL, which checks what you type, runs it, and prints its
value and type. All those with a `>` prompt are run as tests, so what they
show is what you will see. Idyll is still early and still changing, and
[What's missing](#whats-missing) lists what it can't do yet. Notebooks,
derives, macros, the debugger and a few more have pages of their own in
[docs](docs).

**How to read it.** Sections 1 to 14 go in order, and are what most programs
need. Three of them can be read in part the first time:

- [Grades](#grades): no grade has to be written in an ordinary program, so
  its first page is enough.
- [Dependent types](#dependent-types): implicit arguments and traits are
  used everywhere, but auto arguments, which traits are made of, can wait.
- [Pattern matching](#pattern-matching): from
  [Indexed families](#indexed-families) on, it is about types that mention
  values.

Come back to sections 16 to 19, on grades in depth, when you write code that
handles linear values or is generic in how often it uses something. The rest
is to look things up in.

## Contents

1. [Running the REPL](#running-the-repl)
2. [Values and their types](#values-and-their-types)
3. [Functions](#functions)
4. [Type annotations](#type-annotations)
5. [Grades](#grades)
6. [Dependent types](#dependent-types)
7. [Declarations](#declarations)
8. [Let bindings](#let-bindings)
9. [Layout](#layout)
10. [Recursion](#recursion)
11. [Data types](#data-types)
12. [Pattern matching](#pattern-matching)
13. [Effects](#effects)
14. [Modules and packages](#modules-and-packages)
15. [The standard library](#the-standard-library)
16. [Boxes](#boxes)
17. [Grade polymorphism](#grade-polymorphism)
18. [Working out grades](#working-out-grades)
19. [Grades in types](#grades-in-types)
20. [Inference and holes](#inference-and-holes)
21. [How programs run](#how-programs-run)
22. [Reading error messages](#reading-error-messages)
23. [Syntax reference](#syntax-reference)
24. [What's missing](#whats-missing)

---

## Running the REPL

The REPL is part of the `idyll` command. The
[README](README.md#getting-started) says how to install it, or build it from
source. Then:

```sh
idyll                 # the start screen, with a prompt to type at
idyll --plain         # the REPL alone, which this tutorial describes
idyll run File.idl    # check a file and run it
idyll build File.idl  # only check it
idyll notebook a.lidl # open a notebook, or start one
```

The exit status of `run` and `build` is non-zero if any error was reported. A
program of several files, or with dependencies, is a package, which `idyll run`
builds and runs (see [Building and running](#building-and-running-idyll)).

An entry of one line is submitted by **Enter** as soon as it is whole, so
`1 + 2` needs one Enter. One that isn't whole yet keeps reading: a
signature, which is only half a declaration, a line ending in something
that wants more after it (`where`, `of`, `=`, `->`, an open bracket, a
trailing `\`), or one that doesn't parse yet. The new line comes already
indented, two further in after a `where` or an `=`. An entry of several
lines is submitted by an **empty line**. **Alt-Enter**, **Shift-Enter** (on
terminals that report it) and **Ctrl-J** always start a new line: that is
how to begin a definition of several equations without a signature, since
its first equation is whole on its own. Two signatures are taken for whole
entries as well, and need one of these keys after them: one of a name with a
capital letter (`Point : Type` could be an expression with its type), and one
with a `=>` in it.

```idris
> let x = 1
    y = 2
in y

2 : Int
```

Only the first line shows the `>` prompt. This tutorial writes the lines
after it as a file would have them: `y` above is four spaces in, which in a
file puts it under `x`. The REPL's own indentation puts them two further in,
under the first line as the screen shows it, and reads them the same. The
result is printed as `<value> : <type>`, or just `: <type>` for a function or
a type, which have nothing to show. Any problems are printed above it, and
only a program with no errors is run.

A value is written as source would write it. One whose type has a `Debug`
instance is written by it, as `"${x:?}"` would write it: `Just (Ok 3)`, a
`BigInt` as its digits, a map as `Map.fromList #[(1, "one")]`. Numbers,
characters, strings and natural numbers are written as their literals, a
list as `#[1, 2]`, and a value of a type with no `Debug` by its
constructors, `Bag #[1, 2] "b"`.

An entry can also be [declarations](#declarations). Those are remembered:
later entries can use them, until you `:reset` or leave. Each entry is
compiled on its own, as a small package that depends on the entries kept
before it, so an entry costs the same however long the session has been. A
name defined again replaces the earlier one for the entries after it; what
was defined with the earlier one keeps it. A definition of several equations
is one entry, so give it a signature (or start it with **Alt-Enter**):
equations entered one at a time are each a definition of their own.

```idris
> double : Int -> Int
double n = n + n

double : Int -> Int
> double 21
42 : Int
```

| Input                | Effect                                           |
| -------------------- | ------------------------------------------------ |
| *empty line*         | submit an entry of several lines                 |
| `:t <expr>`          | check an entry without running it (`:type`)      |
| `:module`            | list what is defined so far (`:browse`)          |
| `:module <name>`     | what a module of the package declares            |
| `:reload` / `:r`     | read the package again (see below)               |
| `:goals`             | the [goals](#goals), `?name`, left in what is defined so far |
| `:find <query>`      | search, by name or by type (see below)           |
| `:prove <type>`      | look for a term of a type (see below)            |
| `:ir [stages] <code>` | the code at each stage of the compiler (see below) |
| `:time` / `:time <expr>` | time every entry from now on, or just this one |
| `:tour`              | a guided tour of the language (see below)        |
| `:help` / `:h`       | list the commands                                |
| `:quit` / `:q`       | exit (commands run as soon as you press Enter)   |
| `:reset`             | forget the declarations made so far              |
| **Tab**              | complete a name, a keyword, a command, or an `:ir` stage |
| **Ctrl-F**           | find a declaration (see below)                   |
| **Ctrl-C**           | discard the current entry; on an empty one, exit |
| **Ctrl-\\**, and **Ctrl-Z** on Windows | the same as Ctrl-C              |
| **Ctrl-D**           | exit (on an empty entry)                         |

**Inside a package.** `idyll repl --plain`, run in a package (or `idyll
repl --plain <path>`, a directory or file inside one), starts the REPL with
the package loaded: entries are compiled against it, with what it depends
on, and see what its root module sees. Its root's definitions are in scope,
every one of them and not only what it makes `@pub`, and so are its modules,
by name (`Syntax.Expr`), and whatever the root `use`s. `:module Syntax`
lists what a module declares. An entry may define a name the package defines
again, to try a change before making it in the file. A root that ends in an
expression is loaded without it.

When you save a file of the package, the next entry reads the package again
first (`:reload` does it at once). The definitions typed at the prompt are
entered again into the new package, and one that no longer checks is
dropped, with what is wrong with it. If the package itself has errors, they
are shown and the REPL carries on with the version that last checked.
Nothing is fetched: run `idyll build` once to fetch the package's
dependencies.

Without `--plain`, on a terminal, `idyll repl` opens the package as a project
instead: a notebook with the package's file tree beside it (`Space e` hides and
shows it, `Space f` finds a file by name;
[docs/NOTEBOOK.md](docs/NOTEBOOK.md)).

### Finding things, and proving them

**Ctrl-F** opens a finder over the prompt, in the manner of Helix's
pickers: type to narrow the list, **Up**/**Down** to move, **Enter** to put
the name on the prompt where the cursor was, **Esc** to close it. On the
right, if the window is wide enough, is everything known about the one
selected: its type, where it was written, and the `--` comment above it.
`:find` prints the best twelve of the same answers.

A query is a name, matched fuzzily (`shwint` finds `showInt`), or, if it
has an arrow or a `=>` in it or starts with `:`, a type, matched the way
[Hoogle](https://hoogle.haskell.org) matches one. A name with a `.` or a
space in it is matched against the whole path, so `Vector.len` and `vec len`
find `Std.Collections.Vector.len` and not `FileMeta.len`. A type's result
has to fit; arguments in another order, an argument more, or a type more
general than asked for still match, just further down. The first two answers
of twelve:

```idris
:find List a -> Int
fun    Std.Collections.List.length : {a : Type} -> (_ : [0..1] List a) -> Int  (use Std.Collections.List (length))
fun    floor : {a : Type} -> {auto self : Floating a} -> (_ : [1] a) -> Int  (prelude)
```

Grades, implicit binders and effects are left out of the comparison, so
`List a -> Int` finds `length`, whose argument is graded `[0..1]`. An
interface named with `=>` (or `{auto d : ...}`) counts: `Display a => a ->
String` finds `display` before `debug`. A type typed only partway is read
as on its way somewhere too, so `(a -> b) -> List a` already finds
`Std.Collections.List.map`. Among answers equally good, what the prompt can
name already comes first.

The finder shows, for the one selected, how the prompt can name it. Std's
names can always be written in full, but **Enter** writes `len`, not
`Std.Collections.Vector.len`: if it is not in scope yet, the preview says
so, and the `use` that brings it in (`use Std.Collections.Vector (len)`)
is printed and run just before the line it was chosen for. A name a `use
... as V` reaches goes on the prompt as `V.len`. `:find` says the same in
its last column. Std's declarations come with the file and line they are
written on, and their `--` comment.

A query starting with `?` is a type to find a *term* of, which is a
proof, if you read the type as a proposition. **Enter** searches, and
**Enter** again puts the term selected on the prompt. `:prove` prints up to
eight, beginning with the smallest:

```idris
:prove {a : Type} -> a -> a
\x -> x
Std.Function.id
```

The search builds terms from the goal's shape, smallest first: lambdas for a
function's arguments, variables and literals, and functions and constructors
applied to terms of what they take, three deep. Each one is then checked by the
type checker, and only what it accepts is shown, so grades count:
`{a b : Type} -> a -> (y : [1] b) -> a` has no proof, since `\x y -> x` doesn't
use `y`, which is linear. A goal that needs a `case` is beyond the search.

### Looking inside: `:ir`

`:ir` shows what a block of code is at each stage of the compiler, in a
pop-up with a tab for each: **Left**/**Right** (or a tab's number) move
between them, **Up**/**Down**, **PgUp**/**PgDn** and **Home**/**End**
scroll, and **Esc** closes it. The stages are:

| Stage     | What it is                                                     |
| --------- | -------------------------------------------------------------- |
| `tokens`  | the lexer's tokens, after layout: `«{» «;» «}»` are what it inserts |
| `ast`     | the parser's syntax tree                                       |
| `hir`     | names resolved (`n#91`), definitions grouped by what they use  |
| `core`    | the checker's elaborated Core: implicit arguments, boxes and grades explicit |
| `cut`     | Cut, what Idyll's runtimes run (see [How programs run](#how-programs-run)) |
| `inlined` | the same, inlined by the runtimes: small definitions at known calls, and a value matched or called where it is made never made |
| `axcut`   | AxCut, the sequent-calculus IR the inlined Cut is lowered to, which Glade and Silo compile |
| `llvm`    | LLVM IR, Silo's, from the AxCut                                |

`:ir <code>` shows every stage, `:ir core,cut <code>` just those, and `:ir`
alone the last entry. The code can take several lines: start them with
**Alt-Enter**, and end with an empty line. The declarations made so far are in
scope (but not a package the REPL is inside), and the stages from Cut on show
what the block makes together with whatever of the session and the prelude it
uses. The stages after Cut are the runtimes': `glade emit` and `silo emit` make
them. A block of declarations alone is shown lowered with its definitions kept,
though nothing calls them yet. When the output isn't a terminal, the stages are
printed one after another instead.

### Where entries run

Each entry is lowered to Cut and run on Glade, Idyll's bytecode VM, as every
Idyll program is (see [How programs run](#how-programs-run)): the REPL needs
`glade` installed. An entry that is still running after 20 seconds is
stopped, and the prompt comes back (`IDYLL_TIMEOUT` sets how many). `:time`
reports how long each entry took, from checking to answer.

### The tour

`:tour` is a guided tour of the language at the prompt, one step at a time.
Each step explains something and lists examples; `:try` puts the next
example on the prompt, where you can change it before running it, and the
prompt in between is the ordinary one, so try anything you like.

The start screen of bare `idyll` opens the same tour in notebooks, with a
try box for code (docs/NOTEBOOK.md, The tour).

| Command                  | Effect                                        |
| ------------------------ | --------------------------------------------- |
| `:tour`                  | the list of steps (or the current step)       |
| `:tour 7`, `:tour grades` | go to a step, or to where a section starts   |
| `:next` / `:back`        | the next or previous step (`:n`, `:b`)        |
| `:try`                   | put the step's next example on the prompt     |
| `:tour off`              | leave the tour; your definitions stay         |

The examples define names; `:reset` forgets them before you take the tour
again. The steps are in six sections: `basics`, `grades`, `dependent`,
`matching`, `effects` and `modules`. After the last step, `:next` ends the
tour.

### The course

`:learn` opens Learn Dependent Types, a course from types as values to a
well-typed little language, twenty-one lessons in four parts. The last, "Why
dependent types?", shows what they buy in an ordinary program: a check made
once, when data is loaded, and never again. Each lesson is a notebook: the
explanation in its text, what it uses in its code cells, and one exercise,
which the checker marks. Run `idyll` on a terminal and choose
**Learn Dependent Types**, or type `:learn` (or `:learn 4`) at the prompt there
or in a notebook. (It isn't in `idyll --plain`.)

A notebook is one document with one cursor in it: `j` and `k` move a line at a
time through its text and cells alike, `i` types where the cursor is, `Esc`
stops typing, `:` goes to the prompt (as `Tab` does, but in a lesson that asks
a question), and `:q` there leaves. In a lesson `Space L k` checks the
exercise, `Space L h` gives a hint, `Space L s` a solution, and `Space L n`
goes on.

Most lessons ask for a declaration, written or put right in a cell of its own.
A question about what the checker will do is answered in the box at the bottom
of the lesson (in such a lesson `Tab` goes to the box, and `Tab` again on to
the prompt): it is checked as you type, staying neutral while the answer is
half typed, red when it is a whole answer and wrong, and green when it is
right, once you stop typing for a moment. A lesson with an exercise has the
same box, following the exercise cell a moment after each change. Your
notebooks for the lessons are kept in `Learn` in your notebooks folder, and the
lessons done are remembered.

Lesson 15 is on tactic mode: at a notebook's prompt `:tactic ?name` (or
`Space g t` with the cursor in a cell) fills a goal a step at a time, with
`intro`, `exact`, `apply`, `cases`, `induction`, `search` and `undo`, each step
written into the notebook in the goal's place
([docs/NOTEBOOK.md](docs/NOTEBOOK.md)).

### Editing and history

The line editor is [rustyline](https://github.com/kkawakam/rustyline),
with its Emacs key bindings. You can move around a multi-line entry and fix
earlier lines before submitting it. While an entry is unfinished (see
[Running the REPL](#running-the-repl)), Enter inserts a new line wherever the
cursor is.

Pressing Enter on an unfinished entry starts the next line already
indented: two columns in, so that the entry lines up under the prompt as
it would in a file, and then where layout wants the line. That is a level
in after `where`, `of`, `let`, `=` or `->`; level with the first item of a
block still open, such as a `case`'s first alternative; and at the left
edge for the next declaration, as the equation under a signature is. An
entry lined up under the prompt this way is read as it shows. One pasted
with its own indentation is read as it was written.

What you type is coloured as you type it, as an editor colours Idyll:
keywords, types, constructors, functions, other names, literals and
comments, each in Idyll Dark's colour (the VS Code theme's). A name is
coloured by what it means where it is used: `id` is a function if the
session defines it as one, and a parameter is coloured as one. The colours
are 24-bit where the terminal says it has them (`COLORTERM=truecolor`), the
nearest of 256 otherwise, and Idyll Light's where it says its background is
light (`COLORFGBG`).

Submitted entries are kept in `repl_history` in your own data directory
(`~/.local/share/idyll` on Linux, `~/Library/Application Support/idyll` on
macOS, `%APPDATA%\idyll` on Windows), whichever directory the REPL is started
in. **Up** recalls the previous entry *as a whole*, with the cursor at its end.
Pressing **Up** again moves the cursor up through that entry's lines, and once
it reaches the first line the next **Up** recalls the entry before it. **Down**
works the same way in the other direction and finally returns to what you were
typing.

Other useful keys:

| Key                        | Action                                        |
| -------------------------- | --------------------------------------------- |
| Ctrl-A / Ctrl-E            | start / end of the current line               |
| Alt-B / Alt-F              | back / forward one word                       |
| Ctrl-K / Ctrl-U            | delete to the end / start of the line         |
| Ctrl-W                     | delete the previous word                      |
| Ctrl-Y                     | paste the last deleted text                   |
| Ctrl-_ or Ctrl-X Ctrl-U    | undo                                          |
| Ctrl-R                     | search the history (type to narrow it)        |
| Ctrl-P / Ctrl-N            | previous / next entry, skipping line movement |
| Ctrl-L                     | clear the screen                              |

When input isn't a terminal (for example `idyll < file`), entries end where
they do at the prompt, and no line editing is done.

To keep them short, the examples in the rest of this tutorial leave out
the empty line that submits an entry of several lines, and trim error
messages down to their key lines.

Diagnostics use colour and Unicode box-drawing when your terminal
supports them. Set `NO_COLOR=1` to turn colour off, or `FORCE_COLOR=1` to
keep it on when piping output (for example into `less -R`). Pass
`--ascii` to draw diagnostics without box-drawing characters, and
`--no-color` to turn colour off for one run.

## Values and their types

### Numbers

Integers can be written in decimal, hexadecimal, binary or octal. They
all have type `Int`, which is 64 bits: from `-9223372036854775808` to
`9223372036854775807`. Arithmetic wraps around at the ends, the same in
the REPL, in types and in compiled code, because an `Int` is the runtime's
own machine integer. A literal too big for one is an error.

```idris
> 42
42 : Int
> 0xFF
255 : Int
> 0b1010
10 : Int
> 0o755
493 : Int
```

Integers can be added with `+`. It associates to the left and binds
looser than application but tighter than `:` and `->`, so `f 1 + g 2`
means `(f 1) + (g 2)`.

```idris
> 1 + 2
3 : Int
> \(n : Int) -> n + 1
: (n : Int) -> Int
> \(n : Int) -> n + True
Error: type mismatch
   │ ╰── expected Int, but this has type Bool
```

`-` and `*` are the same, and `/` and `%` divide, rounding toward zero.
Dividing by zero stops the program.

A `-` written right before a number, with no space between, is the
number's sign, unless it is right after something it could take the
number from: `-5`, `f -5` (which is `f (-5)`), `(-5)` and `#[1, -2]`
have the number `-5` or `-2` in them, as a pattern does, and the smallest
`Int` can be written. `x-1`, `x - 1` and `(- 1)`, a section, subtract,
as ever. There is no `-` before anything but a number: `0 - x` negates
`x`.

```idris
> -5 + 2
-3 : Int
> (-1.5, -0x10, -9223372036854775808)
(-1.5, -16, -9223372036854775808) : (Float, Int, Int)
> let x = 5 in (x-1, x - -1)
(4, 6) : (Int, Int)
```

```idris
> 17 / 5
3 : Int
> 17 % 5
2 : Int
```

Addition is *computed* while type checking, which matters because types
can mention values (see [Dependent types](#dependent-types)). Here `x` is
accepted at type `f 4` because `f (2 + 2)` is the same type.

```idris
> \(f : Int -> Type) (x : f (2 + 2)) -> (x : f 4)
: (f : Int -> Type) -> (x : f 4) -> f 4
```

A sum only computes once both sides are known numbers. `n + 1` stays as
it is, and sums are compared as written — no laws of arithmetic are
applied, so `f (n + 1)` and `f (1 + n)` are different types:

```idris
> \(f : Int -> Type) (n : Int) (x : f (n + 1)) -> (x : f (1 + n))
Error: type mismatch
   │ ╰── expected f (1 + n), but this has type f (n + 1)
```

### Sized integers and floats

There are integers of other sizes, which wrap at their width: `Int8`,
`Int16`, `Int32`, and unsigned `UInt8`, `UInt16`, `UInt32` and `UInt64`
(`Int64` is another name for `Int`; `Nat8` to `Nat64` are `UInt8` to
`UInt64`, with `toNat8` to `toNat64`, and `Byte` is `Nat8`). A number with
a point in it, `1.5`, is a `Float`, an IEEE double, or a `Float32`, a
single (`Float64` is `Float`). A literal is read at the type wanted, so
`200` is a `UInt8` where one is wanted; with nothing to say which, an
integer is an `Int` and a number with a point a `Float`.

```idris
> (200 : UInt8)
200 : UInt8
> (127 : Int8) + 1
-128 : Int8
> 1.5 * 2.0
3.0 : Float
> (0.5 : Float32) + 0.25
0.75 : Float32
```

What is wanted can come after the literal: in `1 + x`, the `1` waits for
`x` to say what `+` is at.

```idris
> \(x : Int8) -> 1 + x
: (x : Int8) -> Int8
```

`+`, `-`, `*` and `/` work on each (`%` on the integers), and so do the
comparisons; division of an integer rounds toward zero, and dividing one
by zero stops the program, as an `Int`'s does. (Each of these operators is
a method of a [trait](#traits), so a type of your own can have it too.) Two
types never mix: a conversion says which is meant. `toInt` and `toFloat`
take any integer, `toInt8` … `toUInt64` (and `toInt64`) any integer too,
keeping the low bits of what they narrow; `toFloat64` and `toFloat32` take a
float, and `floor` rounds one down to an `Int`.

```idris
> (1 : Int8) + (2 : Int16)
Error: type mismatch
   │ ╰── expected Int8, but this has type Int16
> toInt8 300
44 : Int8
> toUInt8 (0 - 1)
255 : UInt8
> floor (0.0 - 2.5)
-3 : Int
> (300 : Int8)
Error: 300 does not fit in an Int8
   │ ╰── an Int8 is from -128 to 127
> (-1 : UInt8)
Error: -1 does not fit in a UInt8
   │ ╰── a UInt8 is from 0 to 255
```

A float is shown with a fraction, `2.0`, the same in the REPL and on every
runtime. One divided by zero doesn't stop the program: it is `inf`, `-inf`
or `NaN`, as IEEE says.

### Strings

Strings use double quotes and have type `String`.

```idris
> "hello\tworld\n"
"hello\tworld\n" : String
```

Supported escapes:

| Escape        | Meaning                                  |
| ------------- | ---------------------------------------- |
| `\n` `\r` `\t` | newline, carriage return, tab           |
| `\0` `\a` `\b` `\f` `\v` | NUL, bell, backspace, form feed, vertical tab |
| `\\` `\"` `\'` | backslash, double quote, single quote   |
| `\$`          | a dollar, where `${` would start a hole  |
| `\xNN`        | code point, exactly 2 hex digits         |
| `\uNNNN`      | code point, exactly 4 hex digits         |
| `\u{N}`       | code point, 1–6 hex digits in braces     |
| `\UNNNNNNNN`  | code point, exactly 8 hex digits         |

```idris
> "café \x41"
"café A" : String
> "\u00e9a \u{1F600}abc \U0001F600!"
"éa 😀abc 😀!" : String
```

An escape with digits takes exactly as many as it says and no more, so the
text after it is never read as part of it: `"\u00e9a"` is `éa`. Fewer
digits are an error saying how many are wanted; the braced form is the one
for writing a code point without leading zeros.

An unknown escape is reported, and the character after the backslash is
kept as-is so checking can continue.

`++` joins two strings. Like `::`, it groups to the right and binds more
loosely than arithmetic. The prelude's `showInt` writes an `Int` in
decimal, which is how a number becomes something to print:

```idris
> "forty" ++ "-" ++ "two"
"forty-two" : String
> "n = " ++ showInt (40 + 2)
"n = 42" : String
```

A string can have *holes*: `${e}` puts `e` in, written as its type's
`Display` says (a `String` as itself), and `${e:?}` as its `Debug` says,
the way source writes it. A hole holds any expression, a string of its own
included:

```idris
> "n = ${40 + 2}"
"n = 42" : String
> "${(1, "one")} or ${(1, "one"):?}"
"(1, one) or (1, \"one\")" : String
```

`Display` and `Debug` are traits (see [Traits](#traits)): the prelude gives
them for its own types, and a type of your own has them by an instance.

### Characters

A character, `'a'`, has type `Char`: one Unicode scalar value, not one
byte. It takes the same escapes a string does, and `'\''` is a single
quote.

```idris
> 'a'
'a' : Char
> Std.Char.code 'A'
65 : Int
> Std.Char.fromCode 955
'λ' : Char
```

A string is UTF-8, and `Std.String` takes it apart two ways. By its
*bytes*: `byteLength` and `byteOrStop` (a byte, as an `Int`), in constant
time, `slice` (the bytes from one index up to another), `search` (where
one string is found in another, from a byte on, or `-1`) and
`compareBytes` (`-1`, `0` or `1`). And by its *characters*: `chars` gives
them as a list, `toCharArray` as an array, and `fromChars` and
`fromCharArray` make a string of some.

```idris
> use Std.String as S
> S.byteLength "héllo"
6 : Int
> S.toCharArray "héllo"
#['h'; 'é'; 'l'; 'l'; 'o'] : Array Char
> S.slice "hello" 1 3
"el" : String
```

A byte or a code point that is out of range stops the program, as an
array's index does. `Std.String` and `Std.Char` have the rest (see [The
standard library](#the-standard-library)): splitting, trimming, reading a
number, classifying characters.

A character pattern is matched as a number is:

```idris
> kind : Char -> String
kind 'a' = "the first letter"
kind c = "another"

kind : (_ : [1] Char) -> String
> kind 'a'
"the first letter" : String
```

The `[1]` in the answer is a [grade](#grades): it says `kind` uses its
argument exactly once. The checker worked it out, and you can read past it
for now: `kind` has the type it was given, `Char -> String`.

### Booleans and unit

```idris
> True
True : Bool
> ()
() : ()
```

`()` is the unit value, the only one of its type, and as in Haskell the
type is written the same way: `()`. (It is also called `Unit`.)

`and` and `or` are built in, and **short-circuit**: `a and b` is `if a
then b else False`, and `a or b` is `if a then True else b`, so the right
one is computed only if it has to be. `and` binds tighter than `or`, and
both looser than a comparison. `not` is an ordinary function, in
`Std.Bool`. `if c then a else b` chooses by a `Bool`, and always has both
sides.

```idris
> 1 < 2 and 2 < 3
True : Bool
> True or False and False
True : Bool
> if 1 < 2 then "yes" else "no"
"yes" : String
```

### Types are values too

Types are ordinary terms, so they have types as well. The built-in types
`Int`, `String`, `Bool` and `()` all have type `Type`. `Type` can't have
type `Type` itself: that would let a program express Girard's paradox, a
term that runs forever with no recursion in it. Instead there is a tower
of *universes*, each one living in the next:

```idris
> Int
: Type
> Type
: Type 1
> Type 1
: Type 2
```

`Type` is short for `Type 0`. A type in one universe is in every larger
one too, so an `Int` will do wherever a `Type 1` is wanted:

```idris
> (Int : Type 1)
: Type 1
```

A function type lives in the larger of the universes its two sides live
in. So a type that quantifies over types is a universe up from them, as
you'll see when you get to polymorphism.

So a name for a type is a definition like any other, and there is no
`type` keyword for it. An alias is what it stands for wherever it is used,
and a type is shown with it worked out:

```idris
Point : Type
Point = (Int, Int)

Pair : Type -> Type
Pair a = (a, a)
```

## Functions

### Lambdas

A lambda is written `\x -> body`. Give the parameter a type with
parentheses:

```idris
> \(x : Int) -> x
: (x : Int) -> Int
```

Several parameters can be listed at once, and parameters that share a
type can share an annotation:

```idris
> \(x y : Int) -> x + y
: (x : Int) -> (y : Int) -> Int
```

`\x y -> e` is shorthand for `\x -> \y -> e`.

A parameter can be a pattern in parentheses, or a record's, which takes
the argument apart: `\(a, b) -> e` is `\p -> case p of (a, b) -> e`
(see [Pattern matching](#pattern-matching)). Its type is worked out from
the pattern, where nothing else says it.

```idris
> \(a, b) -> a + b + 1
: (Int, Int) -> Int
> (\(x, _) y -> x * y) (6, "unused") 7
42 : Int
```

A pattern that can fail to match, `\(Just x) -> x`, is refused as a
`case` that leaves a value out is.

A parameter may be used any number of times in the body, or not at all,
unless its type says how often: see [Grades](#grades).

### Application

Apply a function by writing its argument after it, separated by a space.
Application binds tighter than anything else and associates to the left,
so `f x y` means `(f x) y`.

```idris
> (\(x : Int) -> x) 5
5 : Int
```

### Function types

The type of a function from `a` to `b` is `a -> b`. The arrow associates
to the right, so `Int -> Int -> Bool` means `Int -> (Int -> Bool)`.

```idris
> Int -> Bool
: Type
```

### Operators

An operator is a function whose name is made of symbols, written between
its two arguments. It is defined like any function, with its name in
parentheses in the signature and between its parameters in the equation.
How it groups with other operators is its **fixity**:

```idris
> infixl 6 <+>
(<+>) : Int -> Int -> Int
a <+> b = a * 10 + b

<+> : (_ : [1] Int) -> (_ : [1] Int) -> Int
> 1 <+> 2 <+> 3
123 : Int
> 1 <+> 2 * 3
16 : Int
```

`infixl 6` says that `<+>` groups to the left, `(1 <+> 2) <+> 3`, and
binds as tightly as `+`: looser than `*`, so `1 <+> 2 * 3` is `1 <+> (2 *
3)`. `infixr` groups to the right, and `infix` neither way, so that `a ==
b == c` asks for parentheses. A level is from 0, the loosest, to 9, and
application is tighter than any. One declaration can name several
operators, `infixl 6 <+>, <->`. The language's own operators have these:

| Operators | Fixity |
| --- | --- |
| `>>` | `infixl 9` |
| `<<` | `infixr 9` |
| `*` `/` `%` | `infixl 7` |
| `+` `-` | `infixl 6` |
| `::` `++` | `infixr 5` |
| `==` `!=` `<` `>` `<=` `>=` | `infix 4` |
| `and` | `infixr 3` |
| `or` | `infixr 2` |
| `\|>` | `infixl 1` |
| `<\|` | `infixr 0` |
| an operator nothing declares, or a name in backticks | `infixl 9` |

A fixity belongs to an operator's spelling, not to one definition of it.
It holds in the module that declares it, in the modules of its package
that import that one, and in the packages that depend on its package. A
declaration may repeat a built-in operator's fixity but not change it.
`infixl`, `infixr` and `infix` are keywords only before a number, and
names anywhere else.

A name in backticks is written between its arguments as an operator is,
as in Haskell: ``a `plus` b`` is `plus a b`. It can be given a fixity,
defined between its parameters, and made a section:

```idris
> infixl 7 `times`
times : Int -> Int -> Int
a `times` b = a * b

times : (_ : [1] Int) -> (_ : [1] Int) -> Int
> (2 `times` 3 + 1, (`times` 10) 5)
(7, 50) : (Int, Int)
```

`x |> f` is `f x`, so that a pipeline reads in the order it runs. `f <| x`
is `f x` too, and saves a pair of parentheses. Both take `x` at the grade
`f` takes it at, whatever that is, so a function that uses its argument
twice, or a builder that may leave it unused (`{ o | width = w }`), goes
through them as a linear one does:

```idris
> use Std.Collections.List (filter, map, sum)
> #[1, 2, 3, 4] |> filter (\n -> n % 2 == 0) |> map (\n -> n * n) |> sum
20 : Int
```

`f >> g` is the function that calls `f`, then `g` on what `f` gave: `x
|> f |> g` with `x` left out. `g << f` is the same function, written the
other way round. A small function that only pipes its argument through is
written that way (docs/STYLE.md):

```idris
> use Std.Collections.List (filter, sum)
> evenSum = filter (\n -> n % 2 == 0) >> sum

evenSum : List Int -> Int
> evenSum (1 :: 2 :: 3 :: 4 :: Nil)
6 : Int
```

A **section** is an operator waiting for one of its operands: `(+ 1)` is
`\x -> x + 1`, and `(10 -)` is `\x -> 10 - x`. The operand a section has
is everything on its side of the operator, so `(* 2 + 3)` is `\x -> x *
(2 + 3)`:

```idris
> ((+ 1) 2, (10 -) 3, (* 2 + 3) 4, (:: Nil) 7)
(3, 7, 20, #[7]) : (Int, Int, Int, List Int)
```

## Type annotations

`e : t` checks `e` against the type `t`. Annotations bind more loosely
than application, so `f x : t` annotates `f x`.

```idris
> 1 : Int
1 : Int
> (\x -> x) : Int -> Int
: Int -> Int
```

Annotations are how you give an unannotated lambda its type — in the
second example, `x` gets its type `Int` from the annotation.

## Grades

Every binder has a **grade**: how many times the function uses it, as in
[Granule](https://granule-project.github.io). A lambda's binder that says
nothing has grade `[]`, *any number of times*, so an ordinary function is
written as in any functional language (a definition's parameters have
theirs worked out instead: see [Worked-out grades](#worked-out-grades)):

```idris
> \(x : Int) -> 5
: (x : Int) -> Int
> \(x : Int) -> x + x
: (x : Int) -> Int
```

A grade says otherwise, in square brackets before the type. Saying how
often a value is used is what lets types describe resources — a file
handle that must be closed exactly once, memory freed exactly once — and
not just data. A bare number is an exact count:

```idris
> \(x : [0] Int) -> 5
: (x : [0] Int) -> Int
> \(x : [2] Int) -> x + x
: (x : [2] Int) -> Int
> \(x : [1] Int) -> x + x
Error: usage mismatch
   │ ╰── x has grade 1, but is used 2 times
```

Exact means exact — grade `2` is not "up to twice":

```idris
> \(x : [2] Int) -> x
Error: usage mismatch
   │ ╰── x has grade 2, but is used once
```

### Ranges

When an exact count is too strict, give a **range**, `lo..hi`. The upper
end can be `∞` (or `inf`, if you can't type it). `0..1` is "at most once",
which is what a function that may ignore its argument needs:

```idris
> \(x : [0..1] Int) -> 7
: (x : [0..1] Int) -> Int
> \(x : [0..1] Int) -> x
: (x : [0..1] Int) -> Int
> \(x : [0..1] Int) -> x + x
Error: usage mismatch
   │ ╰── x has grade 0..1, but is used 2 times
```

`1..∞` is "at least once", and `0..∞` lifts the restriction entirely. That
one is what a binder has when it says nothing, and can be written with
nothing in the brackets:

```idris
> \(x : [1..∞] Int) -> 7
Error: usage mismatch
   │ ╰── x has grade 1..∞, but is used never
> \(x : [] Int) -> x + x + x
: (x : Int) -> Int
```

| Grade | Meaning |
| ----- | ------- |
| `0` | not used at run time |
| `1` | used exactly once (*linear*) |
| `2`, `3`, … | used exactly that many times |
| `0..1` | used at most once (*affine*) |
| `1..∞` | used at least once (*relevant*) |
| `0..∞`, or empty brackets | used any number of times — the default, so usually not written |

A usage fits a grade when every count it might be is one the grade allows:
`1` fits `0..1`, and `0..1` fits `0..5`, but `0..1` does not fit `1`. Usages
can be ranges themselves — calling a function that *may* use `y` uses `y`
`0..1` times:

```idris
> let opt (n : [0..1] Int) : Int = 1 in \(y : [1] Int) -> opt y
Error: usage mismatch
   │ ╰── y has grade 1, but is used 0..1 times
```

The grade is part of the function's **type**, so `(x : [2] Int) -> Int` and
`Int -> Int` are different types, and a lambda checked against a function
type gets its grade from it:

```idris
> (\x -> x + x) : (x : [2] Int) -> Int
: (x : [2] Int) -> Int
```

### Worked-out grades

A definition's parameter that says no grade gets the tightest one its
body allows, of the grades used every day: `1` if it is used exactly
once, `0..1` if at most once, and `[]` otherwise. Never `0`, which would
erase it: say `[0]` for that.

```idris
> inc : Int -> Int
inc n = n + 1

inc : (_ : [1] Int) -> Int
> pick : Bool -> Int -> Int -> Int
pick b x y = if b then x else y

pick : (_ : [1] Bool) -> (_ : [0..1] Int) -> (_ : [0..1] Int) -> Int
> double : Int -> Int
double n = n + n

double : Int -> Int
```

The grade is part of the type, so a caller sees it, and the tighter it is the
more a caller may pass: something it may use only once can go where `inc` takes
its argument, and not where `double` takes its. A function whose grades are
tighter than another's fits where that one is wanted, as `inc` does where
`Int -> Int` is; so does one with fewer effects than are allowed. It fits
inside a data type too, where the type holds what it is made of (uses its
parameter only to the right of every arrow of a field): `Just inc` is a
`Maybe (Int -> Int)`, and a list or an array of functions may hold some whose
grades are tighter or rows smaller than its type says. Not inside a `Ref`,
which may be written to, nor a mutable array, nor a data type with one in it
(`data Cell a = Cell (Ref a)`). Recursion is worked out too: a parameter used
in one equation and handed on unchanged to the recursion in another is used
once, so `plus` on `Nat`s ([Computing in types](#computing-in-types)) takes
both its arguments linearly. A function of functions, like
`twice f x = f (f x)`, uses `x` as often as `f` uses its argument, which a type
`Int -> Int` leaves at `[]`.

A lambda on its own keeps `[]`, as its type may then be what another must
have exactly (a handler's clauses each give one), and so does a parameter
of type `()`. (A `()` may also be left unused whatever its grade says, since
there is nothing in it to lose.)

### Linear modules

A module that is mostly about resources can make `1` the default instead:
`@linear`, on a line of its own at the top, makes every binder in it that
says nothing linear. In the REPL, an entry may start with it, and if the
entry is of declarations, those after it are linear too, until `:reset`:

```idris
> @linear
\(x : Int) -> 5
Error: usage mismatch
   │ ╰── x has grade 1, but is used never
> @linear
\(x : Int) -> x
: (x : Int) -> Int
```

A type is printed as the module it is in reads it: there, `(x : Int)` is
linear, and an unrestricted binder is written `(x : [] Int)`. Nothing is
worked out in a linear module: a parameter that says nothing is linear.
Nearly all of the standard library is in modules that aren't linear, its
parameters' grades worked out as any definition's are. The few that are
linear are `Std.Collections.Mut.Array`, whose arrays are changed in place,
`Std.St`, which threads one through a computation, and the modules of the
traits the operators and literals are, `Std.Ops` and `Std.Num` among them (see
[The standard library](#the-standard-library)). A constructor's field is linear
in every module, so a `List`, a `Maybe` or a pair can hold anything, resources
too.

### Literals at a type variable

A number literal takes the type wanted (see [Numbers](#numbers)). Where
that is a type variable, it is read through the variable's `Integer`
instance, `fromInt` (`Floating`'s `fromFloat`, for one with a point), so
code written once for every integer type may still say `0`. `Integer n` is
all it asks for, since every `Integer` is a `Num` and a `PartialOrd` (see
[Traits](#traits)), which give it `*`, `-` and `==`:

```idris
> factorial : {n : Type} -> Integer n => n -> n ! Div
factorial k
  | k == 0 = 1
  | otherwise = k * factorial (k - 1)

factorial : {n : Type} -> Integer n => n -> n ! Div
> (factorial 20, factorial (toUInt8 5))
(2432902008176640000, 120) : (Int, UInt8)
```

### Linear types

A grade belongs to a binder, and which binder a value ends up in is not
up to the value. Some values must never be shared whatever binder holds
them: a mutable array, written in place, would be seen changing through
any other name for it. So a type can be linear itself. `MArray`, the mutable
array, is, and so is a data type with a field of a linear type, or applied to
one (`Pair (Int []) (MArray Int)`), and an `Array` of them. In every module,
linear or not:

- a variable of a linear type is used at most once, whatever its grade and
  whatever binds it: a parameter, a `let`, or a pattern, `Just m` or `(b, m)`;
- a binder of one that says no grade is `[1]`, so a constructor's field
  or a parameter of one charges what it is given once;
- a value of one is never boxed, `[e]`, to be used more often;
- a linear type is given for a type parameter only of something that holds
  values of that type at most once: a pair, a list, `Maybe`, whose fields
  are linear, but not `dup : {a : Type} -> (x : [] a) -> (a, a)`;
- a top-level definition of one is used at most once by the program,
  a library having none (any module could use it);
- and a value of one is not held where an operation may be resumed more
  than once (`@many`, see [Not going on, going on
  twice](#not-going-on-going-on-twice)): resuming it twice runs the rest
  of the computation twice, each time with the same value.

A function that holds what may be used only once is itself called only
once. That is a lambda that uses an array from outside it, a function given
an array and not yet all its arguments (`hold (new 2 0)`, with `hold m u =
m`), and a clause's lambda that resumes a continuation resumed at most once.
Its type shows as `Once (..)`, which no program writes. It may be called, or
given to a parameter graded `[1]`, and nothing else: a `let` that names one
may use the name once, and where a function that may be called again is
wanted, it is refused. A definition's own parameters are its own, so `hold`
itself is an ordinary function, and `hold m ()` an ordinary call. A
function applied where it is written is called that once, so a handler that
gives back a function of the state to come says so with the function's
type, `((handle body () with ..) : s -> (a, s) ! e) first`, as Std's do.

One way round this is not refused yet: a function that holds a linear value,
made outside a `handle` or passed in at grade `1`, and called after an
`@many` operation, is called again when that operation is resumed twice (the
README's [Known gaps](README.md#known-gaps)).

A value of a linear type is copied out of only for its fields of linear
types; the rest of them, an `Int` beside an array, as often as wanted.

```idris
> use Std.Collections.Mut.Array (MArray, new, write, freeze)
> twice : MArray Int -> (Array Int, Array Int)
twice m = (freeze (write m 0 1), freeze m)

Error: a linear value used more than once
   │ ╰── m is of type MArray Int, which is linear, but is used 2 times
> freeze (write (new 2 0) 0 1)
#[1; 0] : Array Int
```

### Grades flow through calls

If a function uses its argument twice, then everything *in* that argument
is used twice. Here `y` is used once in the text, but `dup` uses it twice:

```idris
> let dup (n : [2] Int) : Int = n + n in \(y : [1] Int) -> dup y
Error: usage mismatch
   │ ╰── y has grade 1, but is used 2 times
> let dup (n : [2] Int) : Int = n + n in \(y : [2] Int) -> dup y
: (y : [2] Int) -> Int
```

This applies to function arguments too. Applying `f` twice needs `f`
twice, and the inner `f x` is handed to a function that may use its
argument any number of times, so it needs `x` (and that `f`) as often:

```idris
> \(f : [2] Int -> Int) (x : Int) -> f (f x)
Error: usage mismatch
   │ ╰── f has grade 2, but is used 1..∞ times
> \(f : [2] (x : [1] Int) -> Int) (x : [1] Int) -> f (f x)
: (f : [2] (x : [1] Int) -> Int) -> (x : [1] Int) -> Int
```

[Working out grades](#working-out-grades) takes this further.

### A term isn't charged for its types

A variable mentioned in a *signature or annotation* is not used by the
term it describes. Types are erased before a program runs, so that is what
grade `0` is for: a variable the program never computes with.

```idris
> \(a : [0] Type) (x : a) -> (x : a)
: (a : [0] Type) -> (x : a) -> a
```

`a` is mentioned three times there and used zero times. *Computing* with
it is different — a type is a value like any other, and returning one is a
use:

```idris
> \(a : [0] Type) -> a
Error: usage mismatch
   │ ╰── a has grade 0, but is used once
> \(a : [2] Type) -> a -> a
: (a : [2] Type) -> Type
```

Likewise, passing something to a grade-`0` parameter doesn't use it.
[Grades in types](#grades-in-types) says more about how types are counted.

## Dependent types

In a *dependent* function type the result type can mention the argument.
Write it by naming the argument:

```idris
(x : a) -> b      -- b may refer to x
a -> b            -- shorthand when b doesn't mention the argument
```

Since types are values, a function can take a type as an argument. This
is how polymorphism works in Idyll — the polymorphic identity function
takes the type first, then a value of that type. The type is only ever
used in other types, so it gets grade `0`:

```idris
> (a : [0] Type) -> a -> a
: Type 1
> (\a x -> x) : (a : [0] Type) -> a -> a
: (a : [0] Type) -> a -> a
```

Its type takes a `Type` as an argument, so it lives in `Type 1`.

Applying it to a type specialises the rest of the type:

```idris
> let id : (a : [0] Type) -> a -> a = \a x -> x in id Int 3
3 : Int
```

Several named arguments can share parentheses, and a grade:

```idris
> (a b : [0] Type) -> a -> (y : [0] b) -> a
: Type 1
```

The result type can depend on an argument in more interesting ways. Here
`b` is a *function* from values to types, so the type of `f y` depends on
the value `y`:

```idris
> let apply (a : [0] Type) (b : [0] (x : [0] a) -> Type) (f : (x : a) -> b x) (y : a) : b y = f y
in apply Int (\n -> Int) (\n -> n) 3

3 : Int
```

`b` is only used in types, so it has grade `0`; and since `b` only ever
appears in types, the `x` it is applied to is never really used either,
which is why its own parameter is `(x : [0] a)`.

> **Naming convention.** As in Haskell, the names you bind, parameters and
> type variables alike, are lower-case: `(a : [0] Type)`, not
> `(A : [0] Type)`. Upper-case names are for types and constructors, and
> for definitions that give a type, as `SortedBy` [below](#auto-arguments).

### Implicit arguments

Passing `Int` by hand gets old. Write the binder in braces instead of
parentheses, `{a : Type} -> t`, and the argument is **implicit**: the
checker works it out from how the function is used. Nothing else about the
function type changes, except that an implicit argument is erased (grade
`0`) unless you give it a grade:

```idris
> let id : {a : Type} -> a -> a = \x -> x in id 3
3 : Int
> let id : {a : Type} -> a -> a = \x -> x in id
: {a : Type} -> (_ : [1] a) -> a
```

A lower-case name a signature mentions and doesn't bind is bound for it, as
an implicit argument, so `{a : Type}` can be left out:

```idris
> swap : (a, b) -> (b, a)
swap (x, y) = (y, x)

swap : {a : Type} -> {b : Type} -> (_ : [1] (a, b)) -> (b, a)
```

An implicit argument is only filled in where there is something to fill
it in *from*. Passed somewhere that doesn't care what it is, a polymorphic
function stays polymorphic, except where what it is passed to wants a type
in `Type`: `id id` would need `a` to be `{a : Type} -> a -> a`, and a type
that quantifies over types is in `Type 1`. So there the inner `id` is
instantiated after all, at a type nothing determines unless something
else does (in `id id 1`, the `1` does). And giving `id` an argument of
too large a type is an error of its own:

```idris
> id : {a : Type} -> a -> a
id x = x

id : {a : Type} -> (_ : [1] a) -> a
> (\f -> f) id
: {a : Type} -> (_ : [1] a) -> a
> id id 1
1 : Int
> id id
Error: unsolved metavariable
   │ ╰── could not infer the implicit argument a
> id Type
Error: universe too large
   │ ╰── the implicit argument a must be a type in Type, but here it would be Type 1, which is in Type 2
```

Braces and parentheses mix freely in one telescope, and several names can
share a pair, just as with explicit arguments:

```idris
> {a b : Type} {r : Grade} (f : a [r] -> b) -> a [r] -> b
: Type 1
```

If nothing determines an implicit argument, that is an error:

```idris
> let phantom : {a : Type} -> Int -> Int = \n -> n in phantom 1
Error: unsolved metavariable
   │ ╰── could not infer the implicit argument a
```

Then say it yourself: an argument in braces is the implicit one the
function's type binds next, as Agda writes it. Those you leave out are
still worked out.

```idris
> let phantom : {a : Type} -> Int -> Int = \n -> n in phantom {Bool} 1
1 : Int
> let pair : {a b : Type} -> a -> b -> (a, b) = \x y -> (x, y) in pair {Int} 1 True
(1, True) : (Int, Bool)
```

The same braces in a pattern name an implicit argument where it is bound:
`{n}` is the implicit argument the type binds next, as a lambda's binder
or among an equation's patterns. It is still erased unless its binder
gives it a grade, so returning one needs `[]`:

```idris
> let twice : {n : [] Int} -> Int = \{n} -> n * 2 in twice {21}
42 : Int
```

In an equation, `{p}` is a pattern like any other, matched against the
argument: here the length a vector's type carries, which is only there at
run time because its binder says `[]`.

```idris
len : {n : [] Nat} -> {a : Type} -> Vec n a -> Nat
len {n} _ = n

isZero : {n : [] Nat} -> Bool
isZero {Z} = True
isZero {S _} = False
```

The implicit arguments no pattern takes are bound as before, by the names
the signature gives them. A pattern in braces where the type has no
implicit argument next is an error.

### Auto arguments

An *auto* argument, `{auto d : t}`, is implicit too, but it is not worked
out from the types around it: it is *found*, by searching for something of
type `t`, as Idris finds them. `t => ..` is one with no name. The search
looks first at the auto binders in scope, innermost first, and then at the
*hints*: the definitions marked `@hint`. This is what [traits](#traits) are
made of, a record of functions found by its type:

```idris
record Describe (a : Type) = { describe : a -> String }

@hint
describeInt : Describe Int
describeInt = Describe { describe = \(n : Int) -> showInt n }

@hint
describeList : {a : Type} -> Describe a => Describe (List a)
describeList = Describe { describe = \(xs : List a) -> "[" ++ items xs ++ "]" }

say : {a : Type} -> {auto d : Describe a} -> a -> String
say x = d.describe x

items : {a : Type} -> Describe a => List a -> String
items Nil = ""
items (x :: xs) = say x ++ ";" ++ items xs

say (1 :: 2 :: Nil)          -- "[1;2;]"
```

`say (1 :: 2 :: Nil)` wants a `Describe (List Int)`: `describeList` gives
one if it is given a `Describe Int`, which `describeInt` is. Inside
`items`, `say x` finds `items`' own auto binder. A hint may come anywhere
in the module: hints are checked before what may want them.

What is searched for has to be known first, so a search waits until the
rest of the definition has said what its type is: in `let xs = Nil in say
(4 :: xs)`, it is `4` that says the list holds `Int`s. Nothing that gives
one, more than one hint that does, or a type that is never known well
enough to look, is an error. An auto argument is used at run time, so its
grade is `[]` unless it says otherwise.

`@{d}` in a pattern names the auto argument the type binds next, as `{n}`
names an implicit one:

```idris
shout : {a : Type} -> {auto d : Describe a} -> a -> String
shout @{e} x = e.describe x ++ "!"
```

That is also how a type keeps the instance it was made with. A list sorted
by an `Ord` is only sorted by *that* `Ord`, so the instance can be one of
its type's arguments, and a definition that names it by `@{o}` finds it
for you:

```idris
> data Sorted (a : Type) (o : Ord a) = Sorted (List a)
use Std.Cmp (Ord)
SortedBy : (a : Type) -> {auto o : Ord a} -> Type
SortedBy a @{o} = Sorted a o

Sorted : (a : Type) -> (o : Ord a) -> Type
Sorted.Sorted : {a : Type} -> {o : Ord a} -> (_ : [1] List a) -> Sorted a o
SortedBy : (a : Type) -> {auto o : Ord a} -> Type
> (Sorted.Sorted (1 :: 2 :: Nil) : SortedBy Int)
Sorted #[1, 2] : Sorted Int (instance Ord Int)
```

An instance with no name of its own is shown by what it is an instance of.
Two `Sorted Int`s made with different orders have different types.

A search is for any type, not only a record's, so it can find a proof. Here
`LTE n m` says that `n` is no more than `m`, and a call of `minus` compiles
only where the hints can build one. The proof is needed only for that, so
it is erased, `[0]`:

```idris
use Std.Num.Nat (Nat)
use Std.Num.Nat.Nat.*

data LTE : Nat -> Nat -> Type where
  Zero : LTE Z n
  Succ : LTE n m -> LTE (S n) (S m)

@hint
zeroLTE : {n : Nat} -> LTE Z n
zeroLTE = LTE.Zero

@hint
succLTE : {n m : Nat} -> {auto p : LTE n m} -> LTE (S n) (S m)
succLTE = LTE.Succ p

minus : (m : Nat) -> (n : Nat) -> {auto p : [0] LTE n m} -> Nat
minus m Z = m
minus (S m) (S n) @{LTE.Succ p} = minus m n @{p}

minus 3 2      -- S Z; and `minus 2 3` is an error, nothing gives its proof
```

### Traits

A *trait* is that record written as what it means: a set of methods, some
with a default, and *instances* that give them for a type.

```idris
trait Describe (a : Type) where
  describe : a -> String
  twice : a -> String
  twice x = describe x ++ describe x

instance Describe Int where
  describe n = showInt n

instance Describe Bool where
  describe True = "yes"
  describe False = "no"
  twice b = "twice " ++ describe b

instance Describe a => Describe (List a) where
  describe Nil = "."
  describe (x :: xs) = describe x ++ "," ++ describe xs

(twice 4, twice False, describe (1 :: 2 :: Nil))
-- ("44", "twice no", "1,2,.")
```

It is sugar, as in Idris. `Describe` is a record of its methods, and each
method a function of the record found for it: `describe : {a : Type} ->
Describe a => a -> String`. An instance is a hint whose value is that
record, its methods given by equations as any definition's are, the
trait's defaults for those it leaves out. So `describe` is found by the
type it is used at, and the instance for lists, which wants its elements',
finds itself for the rest of the list.

A trait may have several parameters: `trait Convert (a : Type) (b : Type)
where ..`, and `instance Convert Int String where ..`. It may have
*superclasses*, written as constraints before its name.
They are fields of its record, found for each instance, and what wants the
trait has them too:

```idris
trait Describe a => Loud (a : Type) where
  shout : a -> String
  shout x = describe x ++ "!"

instance Loud Int where

louder : {a : Type} -> Loud a => a -> String
louder x = shout x ++ " (" ++ describe x ++ ")"
```

What wants several traits lists them in parentheses, before one `=>`: a
signature, an instance, or a trait with several superclasses.

```idris
instance (Describe a, Describe b) => Describe (a, b) where
  describe (x, y) = describe x ++ " and " ++ describe y

introduce : {a b : Type} -> (Describe a, Loud b) => a -> b -> String
introduce x y = describe x ++ ", " ++ shout y
```

`(C a, D b) => t` is the same type as `C a => D b => t`, an argument for
each trait in the order of the list, and is how the type is shown. The list
is a way to write a signature, not a type: `Both a = (C a, D a)` names a
tuple, which a search does not find.

An instance may be written anywhere in its module, before or after what
wants it: one for a type whose fields are of a type written later finds
that type's, and two types that mention each other may have instances that
want each other's. And an instance is seen in its own module and in every
module that uses its module, directly or through others.

Instances are *coherent*: two of one trait whose types unify are an error,
so a search never has two to choose from. And an instance lives with its
trait or with its type, the package that declares one of them, so that two
packages cannot each give the same one. A *named* instance, `instance
loud : Describe Int where ..`, is the exception: it may live anywhere and
overlap anything, because it is never searched for. (The built-in types
and the prelude's, `Int`, `List`, `Array` and the rest, are Std's, so only
it gives their instances of its traits: a package wanting another
`Debug (Array a)` names it.) It is only given by
hand, with `@{..}`, which gives a function its next auto argument:

```idris
instance loud : Describe Int where
  describe n = showInt n ++ "!"

(describe 3, describe @{loud} 3, twice @{loud} 3)
-- ("3", "3!", "3!3!")
```

Arithmetic is traits too, the prelude's: `+` is `Add`'s method, `-`
`Sub`'s, `*` `Mul`'s, `/` `Divide`'s and `%` `Rem`'s, and `Int`'s
instances are the primitives (a call at `Int` *is* the primitive, and costs
no more). Each takes its operands once, as the
primitives do, which is how a grade counts `x + x` as two uses of `x`.
Std gives `Nat` an `Add`, `plus`, so a length is written as it is said,
and `Z + m` is `m` in a type:

```idris
use Std.Num.Nat (Nat)
use Std.Num.Nat.Nat.*

data Vec : Nat -> Type -> Type where
  Nil : {a : Type} -> Vec Z a
  Cons : {n : Nat} -> {a : Type} -> a -> Vec n a -> Vec (S n) a

use Vec.*

append : {n m : Nat} -> {a : Type} -> Vec n a -> Vec m a -> Vec (n + m) a
append Nil ys = ys
append (Cons x xs) ys = Cons x (append xs ys)

append (Cons 1 Nil) (Cons 2 Nil)
-- Cons 1 (Cons 2 Nil)
```

`Num a` asks for `+`, `-` and `*` in one, being a trait of those three
superclasses and no method of its own: `Num a => ..` runs at any number
type, but may say no literal and compare nothing. `Integer`, an integer
type's trait, has `Num` and `PartialOrd` as superclasses, and `Floating`, a
float type's, has `Num`. A type of your own is a `Num` once it says so,
after its instances of the three:

```idris
data V2 = V2 Int Int

use V2.*

instance Add V2 where
  (V2 a b) + (V2 c d) = V2 (a + c) (b + d)

instance Sub V2 where
  (V2 a b) - (V2 c d) = V2 (a - c) (b - d)

instance Mul V2 where
  (V2 a b) * (V2 c d) = V2 (a * c) (b * d)

instance Num V2 where

sumOfSquares : {a : Type} -> Num a => a -> a -> a
sumOfSquares x y = x * x + y * y

(sumOfSquares 3 4, sumOfSquares 0.5 1.0, sumOfSquares (V2 1 2) (V2 3 4))
-- (25, 1.25, V2 10 20)
```

So are comparisons: `==` and `!=` are `PartialEq`'s, and `<`, `>`, `<=`
and `>=` are `PartialOrd`'s (whose superclass is `PartialEq`), as Rust
names them. The prelude gives both for the numbers (the primitives),
`Char` and `String`, and for a `Maybe` or a `Result` of types that have
them; and `PartialEq` alone for `Bool`, `()`, pairs, lists and arrays. A
comparison looks at its operands as often as it
likes, as Rust's borrow theirs, so what it compares is unrestricted.
Std's `Cmp` has `Ord`, for types whose every two values are ordered:
`compare` says how (from `<`, unless an instance says better), and `min`,
`max` and `clamp` want it. A type of your own needs only `==` and `<`; the
rest are defaults, `x <= y` being `x < y` or `x == y`, so that two values
that are neither (a `Float` and NaN) are not `<=` either way. With those,
`instance Ord Size where`, and nothing under it, gives it Std's `Ord`:

```idris
data Size = Small | Large

use Size.*

rank : Size -> Int
rank Small = 0
rank Large = 1

instance PartialEq Size where
  x == y = rank x == rank y

instance PartialOrd Size where
  x < y = rank x < rank y

(Small < Large, Large <= Small, Small != Large)
-- (True, False, True)
```

Nothing makes an `Ord` keep to the laws of an order. An order that is proved
to has a trait of its own, Std's `LawfulOrd a o`, where `o` is the `Ord a`
the proofs are of: a trait's parameter may be a value, an instance even.
`Nat`'s order has one; `Int`'s, `Char`'s and `String`'s compare by
primitives the checker can't see into, and have none. Code that only
compares asks for `Ord a`, and code that needs the laws for both,
`{auto o : Ord a} -> {auto l : LawfulOrd a o} -> ..`.

An instance that only follows the type's shape can be written for you,
with `@derive`. `Debug` writes a value as source writes it, each field by
its own instance and in parentheses where it is an application itself:
`Box "a" "b"`, `Just (Ok 3)`, a record `Point { x = 1, y = 2 }`. `Display`
renders a constructor and its fields, `Box(a, b)`, and a record as its
constructor, `Point(1, 2)`. `PartialEq` says two values are the same
constructor with equal fields; `PartialOrd` orders them by constructor, in
the order they are declared, then by their fields, left to right. Each
parameter of the type that is a type, and that a field's type mentions,
wants the trait too (`Proxy a`, whose `a` no field mentions, is equal to
itself whatever `a` is). The prelude's `Maybe` and `Result` are derived:

```idris
@derive(Display, Debug, PartialEq, PartialOrd)
data Shape a = Dot | Circle Int | Box a a

use Shape.*

(display (Box "a" "b"), debug (Box "a" "b"), Box 1 2 < Box 1 3, "${Just 4}")
-- ("Box(a, b)", "Box \"a\" \"b\"", True, "Just(4)")
```

Those four are the compiler's, and always in scope. A package may have
derives of its own, written in Idyll, and you import one by the name you
write in `@derive`: `use Scythe (Lexer)`, then `@derive(Lexer)`. `use
Std.Macro (Reflect)` brings both a trait and the derive that writes its
instances ([docs/ELAB.md](docs/ELAB.md)).

**Associated types.** A trait is a record, and a record's field may be a
type: so a trait may have one, which each instance gives. That is how a
type that is a function of another is said, rather than with functional
dependencies. A container's elements are its instance's business:

```idris
trait Container (c : Type) where
  Elem : Type
  empty : c
  insert : Elem -> c -> c
  toList : c -> List Elem

instance Container (List Int) where
  Elem = Int
  empty = Nil
  insert x xs = x :: xs
  toList xs = xs

firstOr : {c : Type} -> {auto d : Container c} -> Elem c -> c -> Elem c
firstOr d xs =
  case toList xs of
    Nil -> d
    (x :: rest) -> x

firstOr 0 (insert 5 (empty : List Int))     -- 5
```

In the methods, `Elem` is the instance's own; outside, `Elem c` is the
one the instance for `c` gives, which takes `c` by hand, since nothing
else would say which instance it is. A trait with a field that is a type
lives in `Type 1`, as any record with one does, or with one that binds a
type, `walk : {a : Type} -> Visitor a -> a`.

## Declarations

A program is a list of **declarations**. A definition is two, as in Granule
or Haskell: a *signature* `name : type`, and an *equation* `name patterns =
body`. Types, effects, traits and instances are declarations too. The
program can end with an expression, which is what running it works out.

```idris
> id : {a : Type} -> a -> a
id x = x

id : {a : Type} -> (_ : [1] a) -> a
> flip : {a b c : Type} -> (a -> b -> c) -> b -> a -> c
flip f y x = f x y

flip : {a : Type} -> {b : Type} -> {c : Type} -> (_ : [1] a -> b -> c) -> b -> a -> c
> flip (\(n : Int) (m : Int) -> n + m) 1 (id 2)
3 : Int
```

In a file, that looks like this (`idyll run Program.idl` runs it):

```idris
-- Program.idl
id : {a : Type} -> a -> a
id x = x

id 3
```

Things to know:

- Each line starting in column 1 begins a new declaration; indent the
  lines that continue one (see [Layout](#layout)).
- Declarations can come in any order, and can refer to each other.
- The signature is optional when the type can be inferred, and can be
  written inline for a plain value: `one : Int = 1`.

  ```idris
  > one = 1
  succ (n : Int) = n + one

  one : Int
  succ : (n : [1] Int) -> Int
  ```

- The variables a signature binds implicitly are in scope in the equation,
  so its annotations can mention them: `id x = (x : a)`. A pattern may bind
  a value of the same name, but in a type the name is still the type
  variable: in `Just m -> (\(acc : m) -> acc) m`, of a definition whose
  signature quantifies over `m`, `acc` is an `m` and is given the value.
- The simplest pattern is a name, `x`. In a definition of one equation it
  may have its type and maybe a grade, `(x : [2] Int)`, and `[x]` [opens a
  box](#boxes). A definition may also have several equations, which take
  their arguments apart: see [Pattern matching](#pattern-matching).
- A signature needs an equation, and a name can only be defined once:

  ```idris
  > f : Int -> Int

  Error: the signature for f has no definition
  ```

### Attributes

An **attribute** says something more about a declaration. It goes on a line
of its own above it, above the signature where there is one, and a
declaration may have several:

| Attribute | On | What it says |
| --- | --- | --- |
| `@pub`, `@pub(pkg)`, `@pub(super)` | any | who outside its module may see it: [Visibility](#visibility) |
| `@cfg(condition)` | any | compile it only where the condition holds: [`@cfg`](#conditional-compilation-cfg) |
| `@derive(Debug, PartialEq)` | a data type, a record | write its instances: [Traits](#traits) |
| `@derive_macro(Lexer)` | a signature | it is the derive that `@derive(Lexer)` runs: docs/ELAB.md |
| `@seq(nil = Nil, cons = Cons)` | a data type | what `#[..]` builds it with: [Sequences](#sequences) |
| `@hint` | a signature | a search may find it: [Auto arguments](#auto-arguments) |
| `@terminating` | a signature (a local one too), an instance | it ends, though the checker can't see why: [Div](#div) |
| `@match_pattern` | a signature | a pattern may name it: [Patterns by name](#patterns-by-name-match_pattern) |
| `@test` | a signature | `idyll test` runs it: [Tests](#tests-idyll-test) |
| `@export`, `@export(c_name)` | a signature | C may call it: the package is built as a library |
| `@extract`, `@extract(c_name)` | a signature | it is made into C of its own: docs/LOW.md |
| `@allow("guards")` | any | `idyll lint` passes over it for that rule: docs/LINT.md |
| `@linear` | a module, at its top | what says no grade is linear: [Linear modules](#linear-modules) |

`@native` is only for the prelude and Std. Any other attribute is an error,
except on a data type with a derive written in Idyll, which may read it.

A definition in a `where` or a `let` may have `@terminating`, `@cfg` and
`@allow` too, written the same way, and they mean what they mean at the top
level; the rest are for top-level declarations:

```idris
fib : Int -> Int
fib = loop 0 1
  where
    @terminating
    loop : Int -> Int -> Int -> Int
    loop a b i
      | i == 0 = a
      | otherwise = loop b (a + b) (i - 1)
```

### Doc comments

A declaration's **doc comment** is the run of `--` lines directly above
it. That works for a definition, a data type, a constructor, a field, an
effect or an operation. The editor and the notebook show it on hover, and
the REPL's finder beside the declaration's type. It is Markdown. Attributes
(`@pub`) and a definition's signature, all of its lines, may come between
the comment and the equation. A blank line ends it, so a comment separated
from a declaration by one belongs to no declaration.

```idris
-- Shapes.idl

-- The area of a shape, rounded down.
@pub
area : Shape -> Int
area s =
  case s of
    Circle r -> 3 * r * r
    Square w -> w * w

-- A shape, measured in whole units.
data Shape
  -- a circle, by its radius
  = Circle Int
  | Square Int

use Shape.*
```

A file's first comment, followed by a blank line, says what the module is
for.

## Let bindings

A `let` holds the same declarations, local to one expression.
`let name = value in body` binds a name for use in `body`:

```idris
> let x = 1 in x
1 : Int
```

Add a type signature between the name and `=`:

```idris
> let x : Int = 1 in x
1 : Int
```

### Function definitions

Parameters can go before the `=`, and the type after the parameters is
the **result** type. These two are equivalent:

```idris
let id : (a : [0] Type) -> a -> a = \a x -> x in ...
let id (a : [0] Type) (x : a) : a = x in ...
```

```idris
> let id (a : [0] Type) (x : a) : a = x in id Bool True
True : Bool
```

Parameters in the list can mention earlier ones — `(x : a)` above uses
`a`.

### Several bindings

Separate bindings with `;`, or put each on its own line lined up in the
same column (see [Layout](#layout)):

```idris
> let x = 1; y = True in y
True : Bool
```

```idris
> let x = 1
    y = 2
in y

2 : Int
```

Bindings in one `let` can refer to each other, in any order, so one block
does where another language would chain one `let` after another. It also
means that a binding's own name in it is itself, not an earlier one:
`let x = x + 1` is a recursion, and an error. Give the new value a name of
its own.

A signature can go on a line of its own, as at the top level:

```idris
> let twice : {a : Type} -> (a -> a) -> a -> a
    twice f x = f (f x)
in twice (\n -> n + 1) 0

2 : Int
```

### Taking a value apart

A line can bind a pattern in parentheses, or a record's, rather than a
name: `let (a, b) = e in body` is `case e of (a, b) -> body`, and may
give the type of `e`, `let (a, b) : (Int, Int) = e in ..`. The lines
after it see what it binds, and the lines before it do not: it splits
the block there. A `where` clause takes values apart the same way.

```idris
> let (q, r) = (17 / 5, 17 % 5) in q * 5 + r
17 : Int
> let n = 10
    ((a, b), c) = ((n, 2), 3)
    m = a * b * c
in m

60 : Int
```

As in a lambda, a pattern that can fail to match, `let (Just x) = e`,
is refused: match it with a `case`. A `let` that [opens a box](#boxes),
`let [x] = e in ..`, binds only that.

### One thing after another

`let _ = e in body` runs `e` for what it does, then `body`, and names
nothing. That is how one effect follows another. There is no `do`: an
effect is not a monad, so there is nothing to bind through.

```idris
> let _ = writeLine "one"
    _ = writeLine "two"
in writeLine "three"

one
two
three
() : ()
```

## Layout

Like Haskell, Idyll uses indentation to group things. After `let`, `where`,
`of`, `with` and `cocase`, the column of the first item (a binding, an
alternative, a constructor) sets the column for the whole block:

- a line starting **in that column** begins a new item;
- a line starting **further right** continues the previous one;
- a line starting **further left** ends the block.

```idris
let x = 1
    y = 2      -- same column as x: a new binding
in y           -- further left: the block ends
```

`in` ends a `let`'s block too, so it can go on the same line as the
bindings. It ends no other: a block opened inside the `let`, such as a
`case`'s alternatives, has to be over first. Put the `in` on a line of its
own, which ends both, or the `case` in parentheses. A closing `)` or `]`
ends whatever blocks were opened inside it.

```idris
> let x = case Just 1 of
      Just n -> n
      Nothing -> 0
in x

1 : Int
> let x = (case () of () -> 1) in x
1 : Int
```

**Continuation lines need indenting.** A line that starts in column 1 is
read as the start of a new item, so if you break a line after `in`, indent
what follows:

```idris
let x = 1 in
  x              -- fine
```

### Explicit braces

You can opt out of layout with braces and semicolons. Inside braces, as
inside parentheses and brackets, indentation doesn't matter:

```idris
> let { x = 1; y = 2 } in x
1 : Int
```

## Recursion

A binding can refer to itself — but a recursive binding **must have a
type signature**, because its type can't be worked out from a definition
that uses it:

```idris
> fib : Int -> Int
fib n
  | n < 2 = n
  | otherwise = fib (n - 1) + fib (n - 2)

fib : Int -> Int
> fib 20
6765 : Int
```

The checker can see that `fib` ends: it counts down, and a test stops it. It
sees that too of a recursion that goes on taking its argument apart by
matching, which can even compute inside a type (see [Computing in
types](#computing-in-types)). One it can't see ending says so in its type,
with the effect `Div`; see [Div](#div) for which those are:

```idris
> collatz : Int -> Int
collatz n
  | n == 1 = 0
  | n % 2 == 0 = 1 + collatz (n / 2)
  | otherwise = 1 + collatz (3 * n + 1)

Error: collatz may not terminate
   │ ╰── no argument gets smaller on every round of its recursion, so it has the effect Div
collatz : Int -> Int
> collatz : Int -> Int ! Div
collatz n
  | n == 1 = 0
  | n % 2 == 0 = 1 + collatz (n / 2)
  | otherwise = 1 + collatz (3 * n + 1)

collatz : Int -> Int ! Div
> collatz 27
111 : Int
```

A recursion doesn't have to end to be run. The REPL stops one that
hasn't ended after 20 seconds — which is also what happens to one that
*would* end, but not soon; for those, run the program with `idyll run`,
which waits as long as it takes, or
[compile it to native code](#compiling-to-native-code).

```idris
> let loop : Int -> Int ! Div = \n -> loop n in loop 0
: Int
(still running after 20 seconds; stopped)
```

Mutually recursive bindings work too, as long as each one has a
signature:

```idris
> let even : Int -> Bool
    even n
      | n <= 0 = True
      | otherwise = odd (n - 1)
    odd : Int -> Bool
    odd n
      | n <= 0 = False
      | otherwise = even (n - 1)
in even 10

True : Bool
```

The checker works out which bindings actually depend on each other, so
only genuinely recursive ones need signatures. Non-recursive bindings
can leave theirs off.

### Definitions and usage

A `let` doesn't have a grade of its own: it costs whatever it is used
for. Each use of `y` below is a use of `x`, so `x` is needed twice:

```idris
> \(x : [2] Int) -> let y = x in y + y
: (x : [2] Int) -> Int
```

A definition that mentions no variables costs nothing however often it is
used, which is why `id` and friends can be called freely. A *recursive*
definition might run any number of times, so anything it mentions from
outside is used without restriction:

```idris
> \(x : [1] Int) -> let loop : Int -> Int ! Div = \n -> loop (n + x) in loop 1
Error: usage mismatch
   │ ╰── x has grade 1, but is used an unrestricted number of times
```

## Data types

`if c then a else b` chooses on a `Bool`, and `<` and `==` give one, for
`Int`s and for any type with an instance of their [traits](#traits):

```idris
> if 1 < 2 then "yes" else "no"
"yes" : String
> 2 + 2 == 4
True : Bool
```

Only one branch runs, so a variable is used as *either* branch uses it.
Once in each is once; once in one and not in the other is `0..1`, which a
linear variable doesn't allow:

```idris
> \(b : Bool) (x : Int) -> if b then x else x + 1
: (b : Bool) -> (x : Int) -> Int
> \(b : Bool) (x : [1] Int) -> if b then x else 0
Error: usage mismatch
   │ ╰── x has grade 1, but is used 0..1 times
```

Declare your own types with `data`, as in Haskell or Granule: the type's
parameters, then its constructors with the types of their fields.

```idris
> data Maybe a = Nothing | Just a
use Maybe.*

Maybe : (a : Type) -> Type
Maybe.Nothing : {a : Type} -> Maybe a
Maybe.Just : {a : Type} -> (_ : [1] a) -> Maybe a
> Just (Just True)
Just (Just True) : Maybe (Maybe Bool)
```

A constructor uses each of its fields once, which its type shows as
`[1]`: what goes into a value is in it once, so anything can go in, a value
that may only be used once too. (How often what comes out may be used is
the value's own grade: see [Fields keep their grade](#fields-keep-their-grade).)

A constructor lives under its type, as a variant does in Rust: `Maybe.Just`,
`Maybe.Nothing`. `use Maybe.*` brings them all into scope bare, as here,
and `use Maybe (Just)` just the ones named; without either, write them in
full. So two types may have constructors of the same name, and a type may
have one with its own name, `data Box a = Box a`, written `Box.Box`.

```idris
> data Shape = Circle Int | Square Int

Shape : Type
Shape.Circle : (_ : [1] Int) -> Shape
Shape.Square : (_ : [1] Int) -> Shape
> Shape.Square 3
Square 3 : Shape
> Circle 1
Error: name not in scope: Circle
   │ ╰── a constructor lives under its type: Shape.Circle
```

(The prelude's `List`, `Maybe` and `Result` come with their constructors
in scope: `Nil` and `::`, `Nothing` and `Just`, `Err` and `Ok`. A program's
own `use Maybe.*` puts its own `Maybe`'s ahead of them.)

A constructor takes the type's parameters implicitly, and its fields as a
binder that says nothing takes its argument (see [Fields keep their
grade](#fields-keep-their-grade)). Take a value apart with `case`, one
alternative per constructor, each naming the fields:

```idris
> data Maybe a = Nothing | Just a
use Maybe.*

Maybe : (a : Type) -> Type
Maybe.Nothing : {a : Type} -> Maybe a
Maybe.Just : {a : Type} -> (_ : [1] a) -> Maybe a
> fromMaybe : {a : Type} -> a [0..1] -> Maybe a -> a
fromMaybe [d] m =
  case m of
    Nothing -> d
    Just x -> x

fromMaybe : {a : Type} -> (_ : [1] a [0..1]) -> Maybe a -> a
> fromMaybe [1] (Just 100)
100 : Int
```

That is the Granule paper's `fromMaybe`: the default is used by one
alternative and not the other, so it has to be allowed to go unused —
`a [0..1]`.

- The alternatives line up in a column, like the bindings of a `let`. On
  one line, or inside parentheses, write the braces:
  `case m of { Nothing -> 0; Just x -> x }`.
- A `case` must cover every case. Its patterns can be much more than a
  constructor and its fields: see [Pattern matching](#pattern-matching).
- What comes out of a constructor has the grade of what it came out of:
  a linear value's fields are linear, and a value used freely gives fields
  used freely. A field to be used otherwise is a box, `Maybe (Int [2])`,
  or comes out of a value with a grade that allows it.

### What a data type may hold

A data type lives in `Type` unless its kind says otherwise, so its fields
have to be types in `Type` as well. A type with a field of type `Type` would
be a type of all types — the same paradox as `Type : Type`:

```idris
> data U = U Type
Error: field too large for its data type
   │ ╰── this field's type lives in Type 1, but U lives in Type
```

One that says it lives higher may hold a type: `data U : Type 1 = U Type`.
So a value can hide what type it was made of, and keep what works on it:

```idris
> data Shown : Type 1 where
  Shown : {a : Type} -> a -> (a -> String) -> Shown
use Shown.*

Shown : Type 1
Shown.Shown : {a : Type} -> a -> (_ : [1] a -> String) -> Shown
> render : Shown -> String
render (Shown x f) = f x

render : (_ : [1] Shown) -> String
> render (Shown 3 showInt) ++ render (Shown "!" (\s -> s))
"3!" : String
```

A `Shown` can't go in a `List`, which holds types in `Type` only.

And a type may appear in its own fields only to the right of every arrow.
This is called being *strictly positive*:

```idris
> data Bad = Bad (Bad -> Int)
Error: Bad is not strictly positive
   │ ╰── it appears to the left of an arrow in this field of Bad
```

With that `Bad` you could write a function that takes a `Bad` apart and
applies what it finds to the `Bad` itself. Hand it itself, wrapped in
the constructor `Bad`, and it runs forever with no recursion anywhere. To
the right of an arrow is fine, and so is inside another type that is itself
positive in its parameter, as `List` is:

```idris
> data Rose a = Node a (List (Rose a))
use Rose.*

Rose : (a : Type) -> Type
Rose.Node : {a : Type} -> (_ : [1] a) -> (_ : [1] List (Rose a)) -> Rose a
```

### Lists

Lists are an ordinary data type that is already declared,
`data List a = Nil | (::) a (List a)`. What is built in is only the
spelling: `::` is infix, in expressions and patterns, and associates to
the right. Two more types are declared for you, for what the world's
operations give back (see [The world and `main`](#the-world-and-main)):
`data Maybe a = Nothing | Just a` and `data Result e a = Err e | Ok a`;
and pairs, `data Pair a b = Pair a b`, which are written as
[tuples](#tuples).

```idris
> 1 :: 2 :: 3 :: Nil
#[1, 2, 3] : List Int
> sum : List Int -> Int
sum xs =
  case xs of
    Nil -> 0
    y :: ys -> y + sum ys

sum : (_ : [1] List Int) -> Int
> sum (1 :: 2 :: 3 :: Nil)
6 : Int
```

`sum` uses its list exactly once, and that means something at run time:
nothing else holds a cell, so a runtime can free each as it is matched.

A list can also be written out: `#[1, 2, 3]` is `1 :: 2 :: 3 :: Nil`. (The
`#` is there because bare brackets are the grades'.) That is how the REPL
shows a list, too, however it was made:

```idris
> #[1, 2, 3]
#[1, 2, 3] : List Int
> #[#[1], #[]]
#[#[1], #[]] : List (List Int)
```

The same form is a pattern, and it isn't only for lists: see
[Sequences](#sequences).

### A constructor named for its type

A type with one constructor usually gives it the type's own name. A
constructor lives under its type (`Point.Point`), and once a `use` brings
it in, the bare name stands for both: the type where a type is written —
a signature, an annotation, a field — and the constructor anywhere else,
in an expression or a pattern:

```idris
> data Point = Point Int Int
use Point.*

Point : Type
Point.Point : (_ : [1] Int) -> (_ : [1] Int) -> Point
> flip : Point -> Point
flip (Point x y) = Point y x

flip : (_ : [1] Point) -> Point
> flip (Point 1 2)
Point 2 1 : Point
```

A path says which it means wherever it is written: through the type,
`Point.Point`, is the constructor (for a value inside a type, say), and a
module's, `Std.Sigma.Sigma`, is the type.

### Tuples

`(a, b)` is a pair: the prelude's `data Pair a b = Pair a b`, written as a
tuple in a term, a pattern and a type alike. A longer tuple is pairs
nested to the right, `(a, b, c)` being `(a, (b, c))`, so whatever works on
a pair works on all of them:

```idris
> swap : (Int, Bool) -> (Bool, Int)
swap (n, b) = (b, n)

swap : (_ : [1] (Int, Bool)) -> (Bool, Int)
> swap (1, True)
(True, 1) : (Bool, Int)
> (1, "two", 3)
(1, "two", 3) : (Int, String, Int)
> third : {a b c : Type} -> (t : [0..1] (a, b, c)) -> c
third (x, y, z) = z

third : {a : Type} -> {b : Type} -> {c : Type} -> (t : [0..1] (a, b, c)) -> c
> third (1, "two", 3)
3 : Int
```

`Std.Tuple` has the functions on them: `fst`, `snd`, `swap`, `curry`,
`uncurry`, ...

### Records

A record is a type with one constructor whose fields have names. It is
built with them, in any order, read with `.`, and matched by them:

```idris
> record Point = { x : Int, y : Int }

Point : Type
Point.Point : (x : [1] Int) -> (y : [1] Int) -> Point
Point.x : (self : [0..1] Point) -> Int
Point.y : (self : [0..1] Point) -> Int
> Point { y = 2, x = 1 }
Point 1 2 : Point
> norm : Point -> Int
norm p = p.x * p.x + p.y * p.y

norm : Point -> Int
> norm (Point { x = 3, y = 4 })
25 : Int
> first : (p : [0..1] Point) -> Int
first (Point { x = a }) = a

first : (p : [0..1] Point) -> Int
> first (Point { x = 7, y = 8 })
7 : Int
```

Each field is a function under the type, as the constructor is:
`Point.x p` is what `p.x` means. Reading one field drops the others, so the
record is taken with `[0..1]`, and `norm`, which reads two, takes it as a
binder that says nothing does, with `[]`. A field is found by its name among
the records in scope, or, if none of them has it, among every record the
module may see (as another module's `@pub` one), even one whose type it
writes only with a path, `Geometry.Point`, or does not name at all. A field
not named in a pattern is matched by anything.

A record takes parameters as a data type does, `record Box a = { item : a }`,
and one with a field that is a type, or that binds one, lives in `Type 1`.

Two records may have fields of the same name. Building and matching say
which with the constructor, `Cat { name = "Tom" }`; reading and updating
go by the type of what is read or updated: `c.name` is `Cat.name c` if
`c` is a `Cat`, and `Dog.name c` if it is a `Dog`. That type has to be
known, by the end of the definition for `c.name`, and where it is written
for `{ c | name = "Rex" }`; a signature usually says it, and where it does
not, the error asks for an annotation, `(c : Cat).name`, or for the field
written in full, `Cat.name c`.

`{ p | x = v }` is `p` with `x` replaced: a new record, and `p` as it was.
The old `x` is dropped, so `p` has to be something that may be: `[0..1]` or
`[]`, as `moved`'s is. The new `x` may change what a parameter is:
`{ b | item = "one" }` makes a `Box String` of a `Box Int`.

```idris
> record Point = { x : Int, y : Int }

Point : Type
Point.Point : (x : [1] Int) -> (y : [1] Int) -> Point
Point.x : (self : [0..1] Point) -> Int
Point.y : (self : [0..1] Point) -> Int
> moved : Point -> Point
moved p = { p | x = p.x + 10 }

moved : Point -> Point
> moved (Point { x = 1, y = 2 })
Point 11 2 : Point
```

A field whose value is a variable of its own name can be written as the
name alone: `Point { x, y }` is `Point { x = x, y = y }`, the pattern
`Point { x, y }` binds `x` and `y`, and `{ p | x, y = 2 }` is `{ p | x =
x, y = 2 }`. The one place this does not reach is an update of one field,
`{ p | x }`, which is a row, as `{Log | e}` is; write it `{ p | x = x }`.

```idris
> record Point = { x : Int, y : Int }

Point : Type
Point.Point : (x : [1] Int) -> (y : [1] Int) -> Point
Point.x : (self : [0..1] Point) -> Int
Point.y : (self : [0..1] Point) -> Int
> flipped : Point -> Point
flipped (Point { x, y }) = Point { x = y, y = x }

flipped : (_ : [1] Point) -> Point
> (flipped (Point { x = 1, y = 2 })).x
2 : Int
```

A field's type may mention the fields before it, which makes a record a
dependent pair with names, and keeps its fields consistent by its type:

```idris
> use Std.Num.Nat (Nat)
use Std.Num.Nat.Nat.*
use Std.Collections.Vec (Vec)
> record Sized = { size : Nat, items : Vec size Int }

Sized : Type
Sized.Sized : (size : [1] Nat) -> (items : [1] Vec size Int) -> Sized
Sized.size : (self : [0..1] Sized) -> Nat
Sized.items : (self : [0..1] Sized) -> Vec (size self) Int
> (Sized { size = S (S Z), items = #[1, 2] }).items
Cons 1 (Cons 2 Nil) : Vec (S (S Z)) Int
> Sized { size = S Z, items = #[1, 2] }
Error: type mismatch
```

### Arrays

`#[a; b; c]`, with semicolons, is an **array**: its elements side by side
in memory, any one of them read in constant time. `#[x;]` is an array of
one, and `#[;]` the empty array.

What is done with one is `Std.Collections.Array`'s, brought in by a
`use`:

```idris
> use Std.Collections.Array as Array
> #[10; 20; 30]
#[10; 20; 30] : Array Int
> Array.getOrAbort #[10; 20; 30] 1
20 : Int
> Array.replace #[10; 20; 30] 1 99
#[10; 99; 30] : Array Int
> Array.getOrAbort #[10; 20; 30] 5
: Int
(exited with 1)
```

Arrays are compared with `==`, element by element, and `debug` shows one
as it is written, `#[10; 20; 30]`, when their elements can be; `Std.Hash`
hashes one, so an array can be a key.

An index outside the array aborts: `getOrAbort` checks the index, and if
it is not one of the array's, it performs `Abort` (see [The world and
`main`](#the-world-and-main)), whose message, `Array.getOrAbort: index 5
out of bounds (len 3)`, goes to standard error. Its type says so:

```idris
getOrAbort : {a : Type} -> Array a -> Int -> a ! Abort
```

A pure function that could stop instead would be a term of any type at
all, and so a proof of anything (see [Types are total](#types-are-total)).
The read that is pure, `atProved`, takes a proof that the index is in
range, at grade `0`; `inBounds xs i` is the test a program would make
anyway, `0 <= i` and `i < length xs`, and gives that proof (an
`InBounds i (length xs)`) in the branch where it holds:

```idris
> use Std.Collections.Array as Array
> get : Array Int -> Int -> Int
get xs i =
  case Array.inBounds xs i of
    Just ok -> Array.atProved xs i ok
    Nothing -> 0

get : Array Int -> Int -> Int
> (get #[10; 20; 30] 2, get #[10; 20; 30] 5)
(30, 0) : (Int, Int)
```

The proof is erased, so `atProved` reads with no check at run time: the
only test is the one the program made. A proof for one index, or one
array, is no proof for another; the types tell them apart. Until it is
given the proof, `atProved xs i` is a function like any other, and reads
nothing.

`Array` and the runtime's operations on it are declared in
`Std.Collections.Array` as **natives**: `@native`, on a signature with no
equations, declares something each back end implements itself, so the
declaration is only its type. That type is taken at its word, so only the
standard library may declare one: in a program, `@native` is an error.
Each native (`arrayLen`, `arrayPush`, ...) is wrapped by a function of the
module of the same type, and those are what a program uses:

| Function | Type (all `{a : Type} -> ..`) |
| --- | --- |
| `length` | `(xs : [0..1] Array a) -> Int` |
| `atProved` | `(xs : [0..1] Array a) -> (i : Int) -> (ok : [0] InBounds i (length xs)) -> a` |
| `getOr` | `(d : [0..1] a) -> (xs : [0..1] Array a) -> Int -> a`: `d` outside it |
| `replace` | `(xs : [0..1] Array a) -> Int -> a -> Array a` |
| `push`, `withoutLast` | `Array a -> a -> Array a`; `(xs : [0..1] Array a) -> Array a`, all but the last |
| `slice` | `(xs : [0..1] Array a) -> Int -> Int -> Array a`: from the first index up to the second, clamped |
| `append` | `Array a -> Array a -> Array a` |
| `fromList`, `toList` | `List a -> Array a`, `Array a -> List a` |

An array is persistent: `replace` gives a new array, and the old one is
still there for whoever has it. That costs a copy only when someone does
have it: an array nothing else refers to is changed in place, which the
runtime tells by its reference count. Reading an element drops the rest,
so the array is taken with `[0..1]`, and one used twice is a `[]` value:

```idris
> use Std.Collections.Array as Array
> sumTo : Array Int -> Int
sumTo xs = Array.length xs + Array.getOr 0 xs 0

sumTo : Array Int -> Int
> sumTo #[40; 2]
42 : Int
```

`replace` and `withoutLast` still stop the program outside the array, as
dividing by zero does. What they give is an array, as what dividing gives
is an `Int`: a type that has values anyway, so one that stops proves
nothing that was not so, and they stay pure. `set` and `pop` are the ones
that do not: outside the array, `set` gives it back as it was, and `pop`
of an empty array is the empty array.

The standard library has the rest (see [The standard
library](#the-standard-library)): `Std.Collections.Array` with `map`,
folds, `get` giving a `Maybe`, and indices that carry their proof
(`checkIndex`, `at`), none of which aborts; `Std.Collections.Mut.Array`,
arrays used linearly and so always changed in place, read with
`tryRead`, `readOr`, or `read`, which aborts; and
`Std.Collections.Vector`, persistent vectors built of arrays.

## Pattern matching

### Equations

A function can be defined by several equations. Each one's patterns are
tried in order, and the first to match gives the result. A pattern is a
variable, `_` for anything, a literal, or a constructor with patterns for
its fields; an argument pattern with fields of its own is parenthesised,
as in Haskell.

```idris
> fact : Int -> Int ! Div
fact 0 = 1
fact n = n * fact (n - 1)

fact : Int -> Int ! Div
> fact 10
3628800 : Int
```

Any literal is a pattern: a string, a character or a float, as well as a
number. There are more of these than equations can list, so a match on one
ends with a case for the rest.

```idris
> greeting : String -> String
greeting "en" = "hello"
greeting "fr" = "bonjour"
greeting _ = "hi"

greeting : String -> String
> greeting "fr"
"bonjour" : String
```

Looking at an argument is a use of it, so `fact` uses `n` once to see
whether it is `0` and then twice more, which `n`, saying nothing, allows.
(And no test keeps `n` above `0`, hence `! Div`: see [Div](#div).)

Constructor patterns nest as deep as you like, and `::` works in patterns
as it does in expressions:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> half : Nat -> Nat
half (S (S n)) = S (half n)
half _ = Z

half : (_ : [1] Nat) -> Nat
> half (S (S (S (S (S Z)))))
2 : Nat
> second : List Int -> Int
second (_ :: y :: _) = y
second _ = 0

second : (_ : [0..1] List Int) -> Int
> second (1 :: 2 :: 3 :: Nil)
2 : Int
```

`half` came to `2`, not `S (S Z)`: a value of a type made like `Nat`, one
constructor with no fields and one whose one field is the type itself, is
shown as the number it counts.

`xs@p` matches `p` and names the whole thing `xs` as well. An operator
can be defined by equations too, written infix: `Z + m = m`, with its
signature as `(+) : Nat -> Nat -> Nat`. (Defining `+` hides the prelude's
for the rest of the program. To add a type to those `+` works on, give it an
instance of the trait `Add` instead: see [Traits](#traits).)

### Guards

`| condition = result` picks the first condition that holds, and
`otherwise`, the prelude's other name for `True`, always does. If none
does, matching goes on to the next equation:

```idris
> sign : Int -> Int
sign n
  | n < 0 = -1
  | n == 0 = 0
  | otherwise = 1

sign : Int -> Int
> sign (-5) + 10 * sign 7
9 : Int
```

A `case` takes the same patterns, and guards written with `->`, as many to
an alternative as it needs. If none holds, the next alternative is tried:

```idris
> classify : List Int -> String
classify xs =
  case xs of
    x :: _
      | x < 0 -> "negative"
      | x == 0 -> "zero"
    _ -> "something else"

classify : List Int -> String
> (classify #[-1, 2], classify #[0], classify #[7])
("negative", "zero", "something else") : (String, String, String)
```

### `where`

`where` after an equation defines what its right-hand side uses, as a
`let` does, but after it rather than before. With guards, what it
defines is in scope in each guard and in what the guard chooses. When the
last guard is `otherwise`, the guards are an `if` chain with the `where`
around it, so a value it binds is computed once, before the first guard;
`m` here is worked out once, however many guards are tried. (When no
guard has to hold, the next equation may be tried instead, and a value is
computed again in each guard that is tried.)

```idris
> sign : Int -> Int
sign n
  | m < 0 = -1
  | m == 0 = 0
  | otherwise = 1
  where
    m = n * 3

sign : Int -> Int
> sign (-2) + 10 * sign 5
9 : Int
```

### Coverage

Every case has to be covered. What is missing is said as the patterns you
would write for it, and an equation that nothing can reach is pointed out
as well:

```idris
> both : Bool -> Bool -> Int
both True True = 1
both False _ = 0

Error: the patterns do not cover every case
   │ ╰── missing: True False
both : Bool -> Bool -> Int
```

### Fields keep their grade

What comes out of a value has that value's grade, times the grade its
constructor took it at. A constructor takes a field that says nothing once,
in any module: so a value can be built of anything, and what comes out of
it can be used as often as the value itself can. A field of a value used
freely, as a binder that says nothing is, is used freely; a linear `Nat`
has a linear field, and a linear field has to be used:

```idris
> @linear
data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : Nat -> Nat
> isZero : Nat -> Bool
isZero Z = True
isZero (S n) = False

Error: usage mismatch
   │ ╰── n has grade 1, but is used never
isZero : Nat -> Bool
> isZero : (m : [0..1] Nat) -> Bool
isZero Z = True
isZero (S n) = False

isZero : (m : [0..1] Nat) -> Bool
```

Given as `[0..1]`, `m` may go unused, and so may its field. A value of
grade `0` isn't there at run time to be looked at, so it can be matched on
only where there is nothing to look for, one constructor being all it could
be: a pair, a record, a [proof](#proofs) by `Refl`. Its fields have grade
`0` too.

### Indexed families

`data T : kind where` gives each constructor its whole type, so each one
can say which `T` it builds. A vector's length is part of its type:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> data Vec : Nat -> Type -> Type where
  Nil : Vec Z a
  Cons : a -> Vec n a -> Vec (S n) a
use Vec.*

Vec : Nat -> Type -> Type
Vec.Nil : {a : Type} -> Vec Z a
Vec.Cons : {a : Type} -> {n : Nat} -> (_ : [1] a) -> (_ : [1] Vec n a) -> Vec (S n) a
> Cons 1 (Cons 2 Nil)
Cons 1 (Cons 2 Nil) : Vec (S (S Z)) Int
```

(With `use Vec.*`, this `Nil` hides the list's for the rest of the
program; the list's is still `List.Nil`.) The kind's
arguments are the type's *indices*; parameters can come before the colon
as usual, `data Vec (a : Type) : Nat -> Type where`, and are then the same
in every constructor. A variable that a signature mentions but doesn't
bind, like `n` and `a` here, is bound for you, as an implicit argument in
front; this works in every signature, not just a constructor's. Its type is
worked out from how the signature uses it, and from nothing else: what the
definition does with it doesn't count. If the signature doesn't say what the
type is, it is any type, and is bound too, as `{a : Type}`: given an equality
of any type, `Eq : {a : Type} -> a -> a -> Type`, the signature `sym : Eq x y
-> Eq y x` is `{a : Type} -> {x : a} -> {y : a} -> Eq x y -> Eq y x`. So is
what a larger type leaves open: given `PL : {a : Type} -> List a -> Type`, `f
: PL xs -> Int` is `{a : Type} -> {xs : List a} -> PL xs -> Int`. If you mean
a particular type, write the variable yourself: `f : {x : Int} -> Eq x x -> Int`.

So is a type that is left open anywhere else, the one of `Nil`'s elements in
`PL Nil`, even in a signature that names no variables.

What is bound this way needn't be a type. Given `Q : {n : Nat} -> {a : Type}
-> Vec n a -> Type`, the signature `f : Q v -> Int` leaves both the `a` and
the `n` of `v`'s type open, and is `{a : Type} -> {n : Nat} -> {v : Vec n a}
-> Q v -> Int`. A grade or a row of effects in `v`'s type would be bound too.
The types come first, then the values, each after whatever its own type
mentions, and then the variables you named, in the order you first mention
them. That is the order to give them in by position: `sym {Int} {1} {2}`
gives the type and then `x` and `y`, and `f {Int} {Z} {Nil}` the type, the
length and then `v`.

Nothing in such a signature is left for its body to settle. If it hides a
value or a grade that isn't in the type of one of your variables, it has to say
what that is. (A hidden row of effects is none, as an arrow with no row has
none.) Given `W : {a : Type} -> {y : G a} -> a -> Type`, the signature
`mk : Eq x x -> W x` says nothing of `y`, and is an error, `the signature
leaves something out`. Bind it and give it by hand:
`mk : {y : G a} -> Eq x x -> W {(a)} {(y)} x`. So is a `_` in one: write what
it is.

And nothing a declaration leaves open is ever left for a later one to settle.
A constructor's field has to say what it is of, and so does a definition with no
signature: `same = \x -> x` is an error, `could not infer the type of the
binder x`, even if every use of it is at an `Int`. Give it a signature, or the
binder a type. Inside one definition, a local one may still be settled by how
the rest uses it.

A constructor's implicit arguments come first, and are erased. In a data
type in `Type`, one of them may be a type — too large for it to hold — only
if it is *forced*: one of the indices, so that the type says what it is.
`Nil`'s `a` is; a type hidden in the value is not, and takes a data type in
`Type 1` (see [What a data type may hold](#what-a-data-type-may-hold)).

### Sequences

A literal `#[a, b, c]` is built with the constructors of whatever type is
wanted, if the type says which. `@seq(nil = .., cons = ..)`, on the line
before a data type, names the empty one and the one that puts an element
in front; `List` is declared that way, and with nothing else to go on a
literal is a `List`. A vector can say so too, and then a literal gets its
length into its type for nothing:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> @seq(nil = Nil, cons = Cons)
data Vec : Nat -> Type -> Type where
  Nil : Vec Z a
  Cons : a -> Vec n a -> Vec (S n) a
use Vec.*

Vec : Nat -> Type -> Type
Vec.Nil : {a : Type} -> Vec Z a
Vec.Cons : {a : Type} -> {n : Nat} -> (_ : [1] a) -> (_ : [1] Vec n a) -> Vec (S n) a
> (#[1, 2, 3] : Vec (S (S (S Z))) Int)
Cons 1 (Cons 2 (Cons 3 Nil)) : Vec (S (S (S Z))) Int
> total : Vec n Int -> Int
total #[] = 0
total (Cons x xs) = x + total xs

total : {n : Nat} -> (_ : [1] Vec n Int) -> Int
> total #[4, 5, 6]
15 : Int
```

As a pattern, `#[]` is the empty sequence and `#[x, y]` one of exactly two.
Layout is suspended inside the brackets, so a long literal can run over as
many lines as it likes. With semicolons, `#[a; b]`, it is an array
instead, whatever is wanted: see [Arrays](#arrays).

A type with no constructors for a literal to name, as Std's persistent
`Vector` has none, can still be built by one: with an instance of the
prelude's trait `Sequence`, the literal is read as `fromList` of the list it
would otherwise be, as an integer literal is read through `Integer`. Its
`Element` is what the elements are. `Vector` has one, so a literal is a
vector wherever a vector is wanted, its elements' type worked out from them
if the type wanted doesn't say:

```
> use Std.Collections.Vector (Vector)
use Std.Collections.Vector as V
> V.toList (#[1, 2, 3] : Vector Int)
#[1, 2, 3] : List Int
> V.len (V.append #[1] #[2, 3])
3 : Int
```

A type of a program's own may have an instance too:

```
instance Sequence Bag where
  Element = Int
  fromList xs = Bag xs
```

Such a literal builds, but is no pattern: there are no constructors for
`#[x, y]` to take a vector apart with.

### Matching teaches the types

Matching on a vector is also learning about its length. In `head` below,
the vector's length is `S n`, which `Nil` (of length `Z`) can never have:
so there is no `Nil` case to write, and none is missing.

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> data Vec : Nat -> Type -> Type where
  Nil : Vec Z a
  Cons : a -> Vec n a -> Vec (S n) a
use Vec.*

Vec : Nat -> Type -> Type
Vec.Nil : {a : Type} -> Vec Z a
Vec.Cons : {a : Type} -> {n : Nat} -> (_ : [1] a) -> (_ : [1] Vec n a) -> Vec (S n) a
> head : (v : [0..1] Vec (S n) a) -> a
head (Cons x xs) = x

head : {n : Nat} -> {a : Type} -> (v : [0..1] Vec (S n) a) -> a
> head (Cons 7 Nil)
7 : Int
```

And the other way: in the `Cons` case of a function over `Vec n a`, the
checker knows that `n` is `S m` for the `m` of the tail, and the result
type is worked out with that. A `case` on a variable does the same. That
is *dependent* pattern matching, after Cockx and Abel's elaboration of it
to case trees.

### Computing in types

For `n` to be learned, the types have to compute. A recursive function
the checker can see will always finish can run inside a type; `plus`
takes a smaller `Nat` each time round, so appending two vectors gives one
as long as both:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> data Vec : Nat -> Type -> Type where
  Nil : Vec Z a
  Cons : a -> Vec n a -> Vec (S n) a
use Vec.*

Vec : Nat -> Type -> Type
Vec.Nil : {a : Type} -> Vec Z a
Vec.Cons : {a : Type} -> {n : Nat} -> (_ : [1] a) -> (_ : [1] Vec n a) -> Vec (S n) a
> plus : Nat -> Nat -> Nat
plus Z m = m
plus (S n) m = S (plus n m)

plus : (_ : [1] Nat) -> (_ : [1] Nat) -> Nat
> append : Vec n a -> Vec m a -> Vec (plus n m) a
append Nil ys = ys
append (Cons x xs) ys = Cons x (append xs ys)

append : {n : Nat} -> {a : Type} -> {m : Nat} -> (_ : [1] Vec n a) -> (_ : [1] Vec m a) -> Vec (plus n m) a
> append (Cons 1 Nil) (Cons 2 (Cons 3 Nil))
Cons 1 (Cons 2 (Cons 3 Nil)) : Vec (S (S (S Z))) Int
```

The check is Agda's: every loop of calls, however roundabout, must make
some argument smaller, where smaller means taken out of it by matching or,
for an `Int`, counted towards a bound that a test sets (see [Div](#div)).
That covers ordinary structural recursion, mutual recursion, and
Ackermann's function, which is smaller in one argument or else the same
in it and smaller in the other. A function it can't see finishing has to
say so, with the effect `Div`; it still runs, but it can't be used in a
type at all.

### Proofs

An equality is a data type with one constructor, which only fits when
both sides are the same. Matching on `Refl` teaches the checker that they
are; a function returning an equality is a proof, and a recursive one is
a proof by induction:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> plus : Nat -> Nat -> Nat
plus Z m = m
plus (S n) m = S (plus n m)

plus : (_ : [1] Nat) -> (_ : [1] Nat) -> Nat
> data Eq : Nat -> Nat -> Type where
  Refl : Eq x x
use Eq.*

Eq : Nat -> Nat -> Type
Eq.Refl : {x : Nat} -> Eq x x
> cong : Eq x y -> Eq (S x) (S y)
cong Refl = Refl

cong : {x : Nat} -> {y : Nat} -> (_ : [1] Eq x y) -> Eq (S x) (S y)
> double : Nat -> Nat
double Z = Z
double (S n) = S (S (double n))

double : (_ : [1] Nat) -> Nat
> doubled : (n : Nat) -> Eq (double n) (plus n n)
doubled Z = Refl
doubled (S k) = cong (cong (doubled k))

doubled : (n : [1] Nat) -> Eq (double n) (plus n n)
```

`doubled` needs both halves of this section: `double (S k)` computes to
`S (S (double k))`, which is what `cong` twice gives, and `plus (S k)
(S k)` is two more than `plus k k`.

That last step is arithmetic, not computing. A type made like `Nat`, a
constructor with no fields and one whose only field is the type itself,
is a type of natural numbers, and a function that is seen to add them,
as `plus` is, adds in a type: each side is a number and a sum of what is
unknown in it, so `plus n Z` is `n`, `plus n (S Z)` is `S n`, and `plus n
m` is `plus m n`, with nothing to prove. Matching still sees `Z` and `S`: a
constructor whose type ends in `plus n (S Z)` matches `S k`, with `k`
being `n`. Only addition is: `times n m` and `times m n` still need a
proof.

The standard library has these types ready made: `Std.Num.Nat`,
`Std.Collections.Vec`, `Std.Num.Fin`, and `Std.Eq` with `sym`, `trans`,
`cong` and `subst`. Its `Nat` can be written as numbers and sums, `Vec 3 Int`
and `Vec (n + 1) a`, and is compared as one: checking a `Vec 1000 Int` counts
no thousand `S`s. In a pattern, write `Z` and `S n`.

### Impossible cases and dot patterns

A case that can't happen can be left out, or said with `impossible`,
which the checker holds you to:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> data Fin : Nat -> Type where
  FZ : Fin (S n)
  FS : Fin n -> Fin (S n)
use Fin.*

Fin : Nat -> Type
Fin.FZ : {n : Nat} -> Fin (S n)
Fin.FS : {n : Nat} -> (_ : [1] Fin n) -> Fin (S n)
> noFin : Fin Z -> Int
noFin i impossible

noFin : (_ : [1] Fin Z) -> Int
> nope : Nat -> Int
nope n impossible

Error: not impossible
   │ ╰── some values match these patterns
nope : Nat -> Int
```

What can't happen may be found by looking at any of the arguments: given
`data LTE : Nat -> Nat -> Type` with `LTEZero : LTE Z n` and
`LTESucc : LTE n m -> LTE (S n) (S m)`, a function of an `n`, an `m` and an
`LTE m n` needs no equation for `Z (S m) _`, because nothing is an
`LTE (S m) Z`. An equation that no value matches, given a right-hand side all
the same, is warned about: say `impossible` instead.

A type with no constructors at all is declared with none, `data Void`.

A *dot pattern*, `.e`, stands where matching has already worked out what
must be: in `same n .n Refl = n`, once `Refl` is matched the second
argument is `n`, and the dot says so rather than looking. Being never
looked at, it is best given grade `0`.

### Views and `with`

Sometimes what a function needs to know about its argument is not which
constructor it was made with, but something a function can find out. A
*view* says it in a type: an indexed family whose constructors say what
their index is, and a function that builds one for any value.

```idris
data Nat = Z | S Nat
use Nat.*

double : Nat -> Nat
double Z = Z
double (S k) = S (S (double k))

data Parity : Nat -> Type where
  Even : (k : Nat) -> Parity (double k)
  Odd : (k : Nat) -> Parity (S (double k))
use Parity.*

parity : (n : Nat) -> Parity n
parity Z = Even Z
parity (S Z) = Odd Z
parity (S (S n)) with parity n
  ... | Even k = Even (S k)
  ... | Odd k = Odd (S k)

half : Nat -> Nat
half n with parity n
  ... | Even k = k
  ... | Odd k = k
```

`f ps with e` matches on what `e` is, in a block of equations of its own,
each one the equation's patterns again and then, after a `|`, a pattern for
`e`. `...` is the equation's own patterns, as they were. Matching on `Even k`
teaches the checker that `n` is `double k`, just as matching on a vector's
`Cons` teaches it the length: so the first equation of `parity` gives a
`Parity (double (S k))`, which is a `Parity (S (S (double k)))`. The
equations can also spell their patterns out, saying what the checker has
learned with a dot pattern:

```idris
half : Nat -> Nat
half n with parity n
  half .(double k) | Even k = k
  half .(S (double k)) | Odd k = k
```

What `e` is, wherever the result type mentions it, becomes what each
equation matched: with `decide : (n : Nat) -> Dec (isZero n)`, an equation
of `decide n with isZero n` matching `True` is giving a `Dec True`. A `with`
on a variable, `with b`, matches the variable where it is, as a `case` does,
so whatever else mentions it learns what it is too. The equations under a
`with` cover its cases among themselves, and none falls through to the
equations after; each may have guards (after its `| p`), a `where`,
`impossible`, or a `with` of its own, whose equations then give a `| p` for
each `with` they are under, `f a b | True | False = ..`, or say `... | p`.
docs/VIEWS.md has the rest.

### Patterns by name: `@match_pattern`

A definition marked `@match_pattern` can be named in a pattern, and
matching unfolds it to the constructors it is made of:

```idris
@match_pattern
two : Nat
two = S (S Z)

@match_pattern
succ2 : Nat -> Nat
succ2 n = S (S n)

name : Nat -> String
name Z = "zero"
name (S Z) = "one"
name two = "two"
name (succ2 n) = "many"
```

It is still an ordinary definition, `succ2 two` in an expression is `S (S (S
(S Z)))`, and a pattern naming it is checked and covers its cases as the
constructors it unfolds to would: without the last equation, `S (S (S _))`
is missing. The definition has to unfold to constructors, literals and its
arguments, each argument once at most. A lower-case name in a pattern is
such a definition where that is what the name means, and a new variable
otherwise: a variable of the same name in scope hides it.

(A macro may be called in a pattern as well, `plusTwo!(n)`, and is replaced
by the pattern it writes: [docs/MACROS.md](docs/MACROS.md).)

### Codata and copatterns

A `data` type says how its values are built, and a `case` takes one apart.
A `codata` type turns that around: it says how its values are *observed*,
by its *destructors*, and a value is defined by what each observation gives:

```idris
codata Stream (a : Type) where
  Head : Stream a -> a
  Tail : Stream a -> Stream a

nats : Int -> Stream Int
(nats n).Head = n
(nats n).Tail = nats (n + 1)

ones : Stream Int
ones =
  cocase
    Head -> 1
    Tail -> ones

take : Int -> Stream a -> List a
take n s
  | n <= 0 = Nil
  | otherwise = s.Head :: take (n - 1) s.Tail

take 3 (nats 5)          -- #[5, 6, 7]
(nats 3).Tail.Tail.Head  -- 5
```

A destructor's first explicit argument is the value observed. Destructors
are upper case, like constructors, and live under their type in the same
way: `Stream.Head` names one, and `use Stream.*` brings them all in. One is
applied with a dot, as a field is: `s.Head`, `s.Tail.Head`, `(f x).Tail`. It
is a function too, `Stream.Head s`, and can be passed on by name. The
observed value is used at most once by default, `[0..1]`; a destructor whose
type is `(s : [g] Stream a) -> ..` says otherwise, and a later destructor's
type may mention an earlier one, `Snd : (p : Sigma a b) -> b p.Fst`.

A value is written with `cocase`, an alternative for each destructor, or by
*copatterns*, equations whose left-hand side is projected, one for each
destructor. They may still match on the arguments, `(f (S n)).Tail = ..`,
have guards and a `where` (but no `with`), and nest, `(f p).Tail.Head = ..`.
A destructor that takes more arguments binds them after its name, in either
form: `Walk v -> ..`, `(leaf x).Walk v = ..`. A value with no arguments is
projected by name alone: `ones.Head = 1`.

Coverage is checked as it is for `case`: every destructor needs an
alternative or an equation, and a missing one is named. A codata type with
no destructors has one value, `cocase {}`. Because only one
destructor is ever observed at a time, a linear variable may be used once
in *each* alternative, as it may in each branch of a `case`, where a
record of functions would count every use against it.

A destructor that binds a type makes its codata type large, as a constructor
that hides one does. Here a tree is given by how it is walked:

```idris
codata Visitor (a : Type) where
  VisitLeaf : Visitor a -> Int -> a
  VisitBranch : Visitor a -> a -> a -> a

codata Tree : Type 1 where
  Walk : Tree -> {a : Type} -> Visitor a -> a

leaf : Int -> Tree
(leaf x).Walk v = v.VisitLeaf x

branch : Tree -> Tree -> Tree
(branch l r).Walk v = v.VisitBranch (l.Walk v) (r.Walk v)

summing : Visitor Int
summing =
  cocase
    VisitLeaf x -> x
    VisitBranch l r -> l + r

(branch (leaf 1) (branch (leaf 2) (leaf 3))).Walk summing  -- 6
```

`: Type 1` could be left out, since Idyll infers it when the declaration
gives no kind. A `Tree` can't go in a `List`.

Corecursion has to be *productive*: each observation of what a
definition gives must be answered in finitely many steps. A call of the
definition under a destructor that does not observe it is: `(nats n).Tail
= nats (n + 1)` answers `Tail` before it calls `nats` again, and so does
`Tail -> ones`. So these need nothing said, though
no argument gets smaller. A call observed as often as it is under
destructors, `bad.Head = bad.Head`, would go on for ever, and is refused
as a recursion that may not terminate; so is one observed more often,
`(skip n).Tail = (skip (n + 1)).Tail`. The checker counts the destructors
a call is under where what it gives is what the definition gives, a
method's answer, or a constructor's field; a call given to some other
function, `Tail -> smap f nats`, may be observed there as often as that
function likes, and counts for nothing. Rounds that observe and rounds that
make an argument smaller mix, as they do for arguments alone.

What is not productive can still say so: with `@terminating`, or with `Div`
on the destructor its recursion goes round. With `Tail : Lazy a -> Lazy a !
Div`, observing the tail may not end, but the head is still a value.

Two values of a codata type are the same when every observation of them
is: a `cocase` compares with anything destructor by destructor. A
productive definition unfolds only when it is projected by a destructor it
has an equation for, so `(nats n).Tail` and `nats (n + 1)` are the same,
and `ones.Tail` is `ones`, but `nats n` itself is never unfolded into an
infinite object, and two definitions of the same stream are not the same
(that they agree on every observation is a proof to write, not something
the checker sees). One the checker does not see is productive, taken at
its word by `@terminating` or let off by a `Div`, does not unfold at all.

At run time, a codata value is one Cut object with a method for each
destructor, and a projection calls one. [docs/CODATA.md](docs/CODATA.md) has
the design.

## Effects

### Rows

What a function does besides give its result goes after its type: `a ->
b ! e` is a function from `a` to `b` that may have the effects in the
*row* `e`. A row is a set of effects in braces, `{Log, Div}`, or just one,
`Div`; `{}` is none, and so is leaving it off. A function type with no row
is a promise that calling it does nothing but compute:

```idris
> Int -> Int ! Div
: Type
> Int -> Int ! {}
: Type
```

A lambda's row is whatever its body does, and a function's signature has
to allow what its equations do.

### Div

`Div` is the effect of maybe never finishing. A recursive definition the
termination checker can't see ending (see [Computing in
types](#computing-in-types)) has to say so, on the arrow its recursion
goes round:

```idris
> count : Int -> Int
count n
  | n == 0 = 0
  | otherwise = count (n - 1)

Error: count may not terminate
   │ ╰── no argument gets smaller on every round of its recursion, so it has the effect Div
count : Int -> Int
> count : Int -> Int ! Div
count n
  | n == 0 = 0
  | otherwise = count (n - 1)

count : Int -> Int ! Div
> count 3
0 : Int
```

`count (0 - 1)` goes on for ever: a negative `n` is never `0`. An `Int` has
no constructor a match could take apart, so a recursion on one is seen to
end where a test bounds what it counts. Counting down, a call on `n - 1` (or
`n` less any number) ends where a test says `n` is above a number, as the
guard `n <= 0` does for the one after it; counting up, a call on `i + 1`
ends where a test says `i` is below a number, or below another parameter
passed on as it is. An `Int` wraps, one past the largest being the smallest,
so the step may not take it past the end before the test stops it: a number
in the test must be at least the step from the end, and up to a parameter,
which may be the largest `Int`, the step is `1` and the test is `i < n` (`i
<= n` lets `i` reach the largest, and the next is the smallest):

```idris
> countdown : Int -> Int
countdown n
  | n <= 0 = 0
  | otherwise = countdown (n - 1)

countdown : Int -> Int
> up : Int -> Int -> Int
up i n
  | i < n = up (i + 1) n
  | otherwise = i

up : Int -> Int -> Int
> (countdown 3, up 0 5)
(0, 5) : (Int, Int)
```

A `Nat` has no end to wrap past, but `0 - 1` is `0` again, so `f i = f
(i - 1)` would go on for ever at `0`. A call on `i - 1` ends where a test
around it says `i` is not zero: `| i == 0 = a | otherwise = loop b (a + b)
(i - 1)` is seen to end, as is one under `i > 0` or `i != 0`, and one on `i
- 2` where `i < 2` is false. The checker works out what the test says by
computing it, with `i` at `0`, `1`, `2` and so on, and what `i - 1` is by
computing it with `i` the successor of something, so `pred i`, and a type
of natural numbers of your own with its own tests, count the same. Matching
on `Nat.S k` and recurring on `k` needs no test at all.

Calling a function with `Div` has `Div` too, so it spreads to whatever
uses one, and a program may have it at the top: that is what running it
might do.

A recursion that goes round only inside a lambda whose own type says
`! Div` needs no `Div` of its own: `nats n = Stream { head = n, tail = \u
-> nats (n + 1) }`, with a `tail : () -> Stream ! Div`, gives its stream
at once, and the call runs only where something applies a tail, which has
`Div`. Such a definition is not unfolded in a type, though, as one seen to
end otherwise is. A stream that is [codata](#codata-and-copatterns) needs
no `Div` at all.

A definition that isn't a function says it with its type,
`total : Int ! Div`. It is worked out once, before whatever uses it, and
may never have a value, so what uses it has its effects too, as if it were
called there: a pure definition can't be made of one. With no signature
its type shows what it was found to do:

```idris
> half = if 1 == 1 then 2 else (abort "odd" : Int)

half : Int ! Abort
> double : Int
double = half + half

Error: effects not allowed
   │ ╰── this has the effects Abort, but its type allows none
double : Int
> half + half
4 : Int
```

A function is held to the same: one that says it is pure can't use a
definition with effects, so it declares them, or the definition is one of
no effects after all.

```idris
> limit : Int ! Abort
limit = 10

limit : Int ! Abort
> within : Int -> Bool
within n = n < limit

Error: effects not allowed
   │ ╰── this has the effects Abort, but its type allows none
within : Int -> Bool
> within : Int -> Bool ! Abort
within n = n < limit

within : Int -> Bool ! Abort
```

Because the definition is worked out when the program starts, a handler
around a use of it comes too late to catch what it does: by then it has
been done. `handle config with ...` below would never run, the program
having stopped at `config`. Where the effect is to be handled, make the
definition a function of `()`, which does nothing until it is called:

```idris
> config : () -> String ! Abort
config () = abort "no file"

config : () -> String ! Abort
> handle config () with
  abort why k -> why
"no file" : String
```

When a definition does end, for a reason the checker can't see, the
attribute `@terminating` says so, on the line before its signature:

```idris
> @terminating
halve : Int -> Int
halve n
  | n <= 1 = 0
  | otherwise = 1 + halve (n / 2)

halve : Int -> Int
> halve 8
3 : Int
```

A local definition's signature, in a `where` or a `let`, may have it too.
That is a promise, and nothing checks it: a `@terminating` definition
that loops loops without `Div` to say it might. Such a definition still
isn't computed inside a type, which only a recursion seen to end is. But a
proof made with one that never ends proves nothing, and the checker takes it
as a proof (the README's [Known gaps](README.md#known-gaps)).

An instance is held to the same: a method that calls itself, or is called
by what it calls, must give it something smaller each time round. `show
(Rose x kids) = show x ++ show kids` does, through the instance for lists,
which calls it with pieces of `kids`. What a function gives, as in `show
(reverse kids)`, is not known to be made of such pieces. A method that may
not end says `! Div` in the trait, and `@terminating`, on the line before
`instance`, vouches for one that does. What `@derive` writes needs neither:
it is taken to end, unchecked.

### Types are total

Nothing with effects gets into a type. A type is checked by computing
it, so a type with `Div` in it might never finish being checked, and a
type with any other effect would not be the same type twice:

```idris
> count : Int -> Int ! Div
count n
  | n == 0 = 0
  | otherwise = count (n - 1)

count : Int -> Int ! Div
> data IEq : Int -> Int -> Type where
  IRefl : IEq x x
use IEq.*

IEq : Int -> Int -> Type
IEq.IRefl : {x : Int} -> IEq x x
> (IRefl : IEq (count 1) 0)
Error: a type must be pure
   │ ╰── computing this type has the effects Div
> (\(n : [0] Int) -> 5) (count 1)
Error: an erased argument must be pure
   │ ╰── this has the effects Div, but it is never run, so they could not happen
```

The same goes for an argument a result type depends on, and for anything
that mentions a top-level definition with effects (see [Div](#div)). A
`let` whose right-hand side has effects gives the types a variable, not
its value. This is what makes it safe to rely on a proof no one looks at: an
erased argument of type `Eq n m` is certainly `Refl`, because only total
code can make one, and so a function can match on it without the proof
being there at run time:

```idris
> data Nat = Z | S Nat
use Nat.*

Nat : Type
Nat.Z : Nat
Nat.S : (_ : [1] Nat) -> Nat
> data Eq : Nat -> Nat -> Type where
  Refl : Eq x x
use Eq.*

Eq : Nat -> Nat -> Type
Eq.Refl : {x : Nat} -> Eq x x
> data Vec : Nat -> Type -> Type where
  Nil : Vec Z a
  Cons : a -> Vec n a -> Vec (S n) a
use Vec.*

Vec : Nat -> Type -> Type
Vec.Nil : {a : Type} -> Vec Z a
Vec.Cons : {a : Type} -> {n : Nat} -> (_ : [1] a) -> (_ : [1] Vec n a) -> Vec (S n) a
> cast : (p : [0] Eq n m) -> Vec n a -> Vec m a
cast Refl v = v

cast : {n : Nat} -> {m : Nat} -> {a : Type} -> (p : [0] Eq n m) -> (_ : [1] Vec n a) -> Vec m a
> cast Refl (Cons 1 Nil)
Cons 1 Nil : Vec (S Z) Int
```

A value of grade `0` with more than one constructor it could be still
can't be matched on: choosing between them would mean looking at it.

"Only total code" means a pure term must not fail either. One that stops
the program is, to the types, a value of whatever type it was given: if
reading past the end of an array were pure, `getOrAbort #[;] 0 : Void`
would be a proof of `Void`, and from that anything follows. So what can
fail at run time, giving a value of any type, has an effect that says
so, as `Std.Collections.Array.getOrAbort` has `Abort`; or it takes a
proof that it won't, as `atProved` does (see [Arrays](#arrays)):

```idris
> use Std.Collections.Array as Array
> data Void

Void : Type
> boom : Void
boom = Array.getOrAbort #[;] 0

Error: effects not allowed
   │ ╰── this has the effects Abort, but its type allows none
```

(Dividing by zero and `Array.replace` past the end still stop the program:
what they would give is an `Int` or an array, types with values anyway,
so stopping instead proves nothing that was not so.)

### Your own effects

`effect` declares an effect and its *operations*, each with the type of
what it takes and what it gives:

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> sum3 : () -> Int ! Ask
sum3 u = ask () + ask () + ask ()

sum3 : () -> Int ! Ask
> sum3 ()
Error: unhandled effects
   │ ╰── the program has the effects Ask, and nothing handles them
```

Calling an operation *performs* it. `handle` says what that does:

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> sum3 : () -> Int ! Ask
sum3 u = ask () + ask () + ask ()

sum3 : () -> Int ! Ask
> handle sum3 () with
  ask _ k -> k 10

30 : Int
```

In a clause `op x k -> e`, `x` is what the operation was given, and `k`
is the rest of the handled computation, from the operation on, waiting
for what the operation gives back. Calling `k 10` answers `ask ()` with
`10` and goes on; the handler stays in force for the rest, so each `ask`
comes to it. A handler has a clause for every operation of one effect,
and takes that effect out of the row: what is left is what the whole
`handle` has.

An operation takes as many arguments as its type has arrows:
`store : Int -> Int -> ()` takes two, is performed once it has both, and
its clause names them both, `store key n k -> ..`.

A clause's parameters may be annotated as a lambda's binders are,
`store (key : Int) (n : [] Int) k -> ..`, and `k` too. What is written must
be what the operation's type gives, as a lambda's binder must be what the
function type wanted gives: each argument comes at the grade its
operation takes it at, so a clause uses it as often as that says, `_`
included. To let a handler leave an argument unused, or use it more than
once, its operation must take it so:

```idris
> effect Sink where
  put : (x : [1] Int) -> Int
  say : (s : [] String) -> ()

Sink : Effect
put : (x : [1] Int) -> Int ! Sink
say : (s : String) -> () ! Sink
> handle put 1 with
  put (_ : [0] Int) k -> k 0
  say s k -> k ()
Error: binder grade does not match the expected function type
   │ ╰── _ is written with grade 0, but the type says 1
> handle put 1 with
  put _ k -> k 0
  say s k -> k ()
Error: usage mismatch
   │ ╰── _ has grade 1, but is used never
   │ Help: put's type gives this argument the grade 1, and a clause for put must use it so; to use it never, give it a grade that allows that in put's type, as (x : [] ..) does
> handle put 20 + put 1 with
  put (x : [1] Int) k -> k (x * 2)
  say (_ : [] String) k -> k ()

42 : Int
```

What an operation takes may be something that performs the same effect, such
as a task for a scheduler to start:

```idris
> data Task = Task (() -> () ! Sched)
effect Sched where
  fork : Task -> ()

Task : Type
Task.Task : (_ : [1] () -> () ! Sched) -> Task
Sched : Effect
fork : Task -> () ! Sched
```

What it gives back may not. An effect is made of what its operations take, as a
data type is of its fields, and what one gives back is the handler's to say: to
the left of an arrow, as far as being [strictly
positive](#what-a-data-type-may-hold) goes. A handler could otherwise
answer a computation with itself:

```idris
> data Later (e : Effect) = Later (() -> Int ! e)
effect Next where
  next : () -> Later Next

Error: Next is not strictly positive
   │ ╰── it appears in what next gives back, which a handler supplies
```

### Not going on, going on twice

`k` needn't be called at all. Then the clause's value is the whole
`handle`'s — an exception. A `return` clause says what becomes of the
value when the computation finishes instead:

```idris
> effect Fail where
  fail : () -> Int

Fail : Effect
fail : () -> Int ! Fail
> safeDiv : Int -> Int -> Int ! Fail
safeDiv a b
  | b == 0 = fail ()
  | otherwise = a / b

safeDiv : (_ : [0..1] Int) -> Int -> Int ! Fail
> handle safeDiv 7 0 with
  return x -> x
  fail _ k -> 0

0 : Int
```

`Std.Exn` has this ready made: `throw`, whose type `{a : Type} -> e -> a`
fits wherever it is written, since it never comes back, and `toResult` and
`catch` to handle it.

Or `k` can be called more than once, if the operation allows it. Here it
tries both answers:

```idris
> effect Choose where
  @many flip : () -> Bool

Choose : Effect []
flip : () -> Bool ! Choose
> pick : () -> Int ! Choose
pick u = if flip () then 1 else 10

pick : () -> Int ! Choose
> handle pick () with
  flip _ k -> k True + k False

11 : Int
```

How often a clause resumes is `k`'s grade — `0` for an exception, `1`
for the usual case, more for backtracking — and like any grade it is
worked out from the clause, not written. An operation says how often its
handlers may resume it: unmarked, at most once, and `@many` for more. A
clause that resumes an unmarked operation twice is an error:

```idris
> effect Coin where
  toss : () -> Bool

Coin : Effect
toss : () -> Bool ! Coin
> handle (if toss () then 1 else 2) with
  toss _ k -> k True + k False
Error: toss is resumed more than once
   ╭─[ <input>:7:3 ]
   │
 7 │   toss _ k -> k True + k False
   │   ──────────────┬─────────────
   │                 ╰─────────────── this clause may resume toss more than once, and Coin declares it to be resumed at most once
───╯
```

The declaration is on the operation rather than the handler because
compiled code needs it where the operation is performed, which knows
nothing of the handler that will take it. Resumed at most once, a
continuation can live on the stack; resumed more, it has to live on the
heap.

An effect can have parameters, as a data type can: `effect State (s :
Type) where get : () -> s; put : s -> ()`. A handler that returns a
function threads the state through, calling `k` with the state still to
come; `Std.State` is that effect and its handlers.

A row has one of each effect, whatever its parameters: an operation is
told apart by its name, so a handler of `State String` around a
computation that also had `State Int` would answer the `get`s of both.
`{State String, State Int}` is an error, written or worked out from what
a body does (`a row has one State at most`), and so is `{State s, State
t}` of two type variables; `{State _, State Int}` is the one `State Int`.
Two states are one state of a pair, or an effect of each.

So a row variable beside an effect, `{State s | e}`, stands for effects
with no other `State` in them, and the signature that binds it is what
says so: every use of a function gives `e` such a row. A handler of
`State` around something whose row ends in a variable is fine where the
signature puts `State` beside that variable, as `Std.State`'s `run`
does, `s -> (() -> a ! {State s | e}) -> (a, s) ! e`, and an error where it
says nothing of it, as `(() -> Int ! e) -> Int ! e` says nothing: a caller
could give that `e` a `State String`, whose `get`s the handler would answer
with its own state.

### Effect polymorphism

A row can end in a variable, which stands for whatever else there is.
It is bound for you, like any lower-case name a signature doesn't bind,
so a function can take whatever effects its argument has:

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> sum3 : () -> Int ! Ask
sum3 u = ask () + ask () + ask ()

sum3 : () -> Int ! Ask
> twice : (() -> Int ! e) -> Int ! e
twice f = f () + f ()

twice : {e : Effect} -> (() -> Int ! e) -> Int ! e
> handle twice sum3 with
  ask _ k -> k 1

6 : Int
```

A row variable stands for effects whose operations are resumed at most
once, which is what lets code polymorphic in it keep its continuations on
a stack: its kind is `Effect`. An effect with an `@many` operation, like
`Choose` above, has kind `Effect []`, effects resumed any number of times,
and is not taken by such a variable. A function that takes them says so,
and binds its row variable at `Effect []`, which takes the others too:

```idris
> effect Choose where
  @many flip : () -> Bool

Choose : Effect []
flip : () -> Bool ! Choose
> pick : () -> Int ! Choose
pick u = if flip () then 1 else 10

pick : () -> Int ! Choose
> twice : (() -> Int ! e) -> Int ! e
twice f = f () + f ()

twice : {e : Effect} -> (() -> Int ! e) -> Int ! e
> handle twice pick with
  flip _ k -> k True + k False
Error: these effects may be resumed more than once
> twiceM : {e : Effect []} -> (() -> Int ! e) -> Int ! e
twiceM f = f () + f ()

twiceM : {e : Effect []} -> (() -> Int ! e) -> Int ! e
> handle twiceM pick with
  flip _ k -> k True + k False

44 : Int
```

(Handlers are deep, so each `flip` in `twiceM` tries both answers.)

### Functions with different effects

One row variable is enough for a function that runs two others. `compose f g`
does what `f` does and what `g` does, so its row is both of theirs, and `e`
is that row wherever it is used. A function with fewer effects fits where
more are allowed, so `compose` takes a function that logs and one that
asks, and is then at `{Ask, Log}`:

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> effect Log where
  log : Int -> ()

Log : Effect
log : Int -> () ! Log
> addAsk : Int -> Int ! Ask
addAsk n = n + ask ()

addAsk : (_ : [1] Int) -> Int ! Ask
> logged : Int -> Int ! Log
logged n = let _ = log n in n

logged : Int -> Int ! Log
> compose : (b -> c ! e) -> (a -> b ! e) -> a -> c ! e
compose f g x = f (g x)

compose : {b : Type} -> {c : Type} -> {e : Effect} -> {a : Type} -> (_ : [1] b -> c ! e) -> (a -> b ! e) -> a -> c ! e
> both n = compose logged addAsk n

both : (n : Int) -> Int ! {Ask, Log}
> handle (handle both 1 with { ask _ k -> k 10 }) with { log _ k -> k () }

11 : Int
```

With no signature, `both`'s row is what it was found to do: `{Ask, Log}`,
and no more. Given a signature, what it does still has to fit:
`both : Int -> Int ! Log` is an error, since `addAsk` asks.

### Naming a row

`effect App = {Log, Ask}` names a row, to write in a signature as any
effect is: `! App`, or `! {App | e}` with a variable for more. It is an
ordinary definition of a term of type `Effect` (or `Effect []`, if what it
names has an operation declared `@many`), and what it names is what is
shown. It may have parameters, `effect Stateful s = {State s, Div}`, as
a type can.

A type may take a row too, as `record Box (e : Effect) = { run : () -> Int
! e }` does, and a row in braces is its argument as it would be after a
`!`: `Box {Fs}`, `Box {Fs, Console}`, `Box {Log | e}`. (`f {a}` gives an
implicit argument elsewhere; to a type that takes none, and takes an
effect, the braces are a row.) An effect's own arguments may be any
type, a tuple's among them: `! State (String, Int)`.

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> effect Ask2 = {Ask, Div}

Ask2 : Effect
> sum3 : () -> Int ! Ask2
sum3 u = ask () + ask () + ask ()

sum3 : () -> Int ! {Div, Ask}
```

### The world and `main`

The effects a program's top level may still have are the ones the
runtime handles itself: everything in `Eff`, which `Std.Eff` declares as

```idris
effect Eff = {Console, Stdin, Terminal, Fs, Process, Net, Random, Entropy, Time, Test, Abort, Log, Mut, Div, Thread}
```

with these operations (`Div` has none; `Maybe` and `Result` are declared
alongside, `data Maybe a = Nothing | Just a` and `data Result e a = Err e |
Ok a`):

| Effect | Operations |
| --- | --- |
| `Console` | `writeOutput : String -> ()`, `writeError : String -> ()` (to standard error), `readLine : () -> Maybe String` |
| `Stdin` | `readExact : Int -> Maybe String`: exactly so many bytes of input, as text, or `Nothing` if it ends first (a message framed by its length, as the Language Server Protocol's are) |
| `Terminal` | `rawMode : Bool -> Bool` (raw mode on or off; whether the terminal took it), `readKey : () -> TerminalEvent` (the next key, paste, change of size or end of input, as numbers: `Std.Terminal` reads them), `terminalSize : () -> (Int, Int)` (columns and rows, `(0, 0)` with no terminal) |
| `Fs` | `readToString : String -> Result String String`; `readBytes : String -> Result String (Array UInt8)` and `writeBytes : String -> Array UInt8 -> Result String ()`, a file's bytes whatever they are; `writeString`, `appendString : String -> String -> Result String ()` (a path, then the text); `removeFile`, `createDir`, `createDirAll`, `removeDir`, `removeDirAll : String -> Result String ()`; `rename : String -> String -> Result String ()`; `copy : String -> String -> Result String Int` (how many bytes it copied); `listDir : String -> Result String (Array String)`; `exists`, `isFile`, `isDir : String -> Bool`; `metadata : String -> Result String FileMeta`, a record of `isFile`, `isDir`, `len` (in bytes), `readonly` and `modified` (milliseconds since 1970). Each takes its strings and bytes at `[]`, so a handler may look at a path as often as it likes before passing the operation on |
| `Process` | `exit : Int -> ()`, `currentPid : () -> Int`, `currentExe : () -> String` (the executable running: the program Silo built, or Glade), `currentDir : () -> String`, `argv : () -> Array String`, `getEnv : String -> Maybe String`, `setEnv : String -> String -> ()`, `removeEnv : String -> ()`, `isTerminal : Int -> Bool`; `spawnCaptured` and `spawnInherited`, which run another program to its end (`Std.Process`'s `run` is the way to call them); and `ffiOpen`, `ffiCall` and the others that `Std.Ffi` calls C with |
| `Net` | TCP sockets and TLS sessions by the runtime's handles, `Int`s, each operation but `tcpClose` giving a `Result String _`: `tcpListen`, `tcpConnect : String -> Int -> ..` (a host and a port), `tcpAccept`, `tcpRead`, `tcpWrite`, `tcpClose`, `tcpTimeout`, `tcpLocalPort`, `netResolve`, `tlsConnect`, `tlsAccept` (`Std.Net` and `Std.Tls` are written over them) |
| `Random` | `nextInt : () -> Int`, `intBetween : Int -> Int -> Int` (from the first, up to but not including the second), `nextSeed : () -> Int` (`Std.Random` has the rest: a seeded generator, `nextFloat`, shuffling) |
| `Entropy` | `secureBytes : Int -> Array UInt8`, that many bytes from the operating system's secure generator, for keys, nonces and tokens: never seeded, so no handler of `Random` answers it (`Std.Random` has `secureToken`, `secureInt` and `secureBetween` over it; see [Secure randomness](#secure-randomness)) |
| `Time` | `now : () -> Int` (milliseconds since 1970), `monotonic : () -> Int` (nanoseconds, for measuring), `sleep : Int -> ()` (milliseconds; `Std.Time` has clocks of your own, timing and dates) |
| `Test` | `fail : String -> ()`, which stops the program (`Std.Test` has the assertions) |
| `Abort` | `abort : {a : Type} -> String -> a`, which gives up: unhandled, it writes its message to standard error and exits with status 1 |
| `Log` | `logAt : Int -> String -> ()`, a line at a level from 0 (debug) to 3 (error): unhandled, it goes to standard error with the time and level, if `IDYLL_LOG` lets it (`Std.Log` has `info` and the rest, and handlers that capture or silence it) |
| `Mut` | no operations a handler could take: `Ref.new : {a : Type} -> a -> Ref a ! Mut`, `Ref.get : {a : Type} -> Ref a -> a ! Mut` and `Ref.set : {a : Type} -> Ref a -> a -> () ! Mut` (with `use Std.Ref as Ref`) are the runtime's own, on cells (`Ref a`) that may be shared, held in many places and changed through any of them (`Std.Ref` has the rest: `modify`, `swap`, `bump`, ...) |
| `Thread` | no operations a handler could take: starting a green thread, waiting for one, and a channel's sending and receiving are the runtime's own (see [Threads](#threads)) |

The runtime prints only strings. `writeLine` and `println` are ordinary
prelude functions over `writeOutput`, not operations, so a handler of
`Console` sees what they write as `writeOutput`. Likewise `readDir : String ->
Result String (List String)` and `args : () -> List String` are prelude
functions over `listDir` and `argv`, giving lists of what they give as
arrays:

```idris
writeLine : String -> () ! Console
writeLine s = writeOutput (s ++ "\n")

println : Int -> () ! Console
println n = writeLine (showInt n)
```

`writeLine` takes its string at `[1]`, and `println` its number at `[]`,
because writing a number out looks at it more than once: a linear `Int`
can't be passed to it.

An operation of one of them that no handler of the program's own takes
is done by the runtime:

```idris
> writeLine "hello"

hello
() : ()
> exists "no/such/file"
False : Bool
> let n = intBetween 1 7 in n < 7
True : Bool
```

They are effects like any other, so a handler of your own can take one
instead: to test code that rolls dice, say, with dice that always land
in the middle. (`Std.Random`'s `withSeed` and `Std.Console`'s `withInput`
and `withOutput` are handlers of this kind.)

```idris
> dice : () -> Int ! Random
dice () = intBetween 1 7

dice : () -> Int ! Random
> handle dice () + dice () with
  nextInt _ k -> k 4
  intBetween lo hi k -> k ((lo + hi) / 2)
  nextSeed _ k -> k 0

8 : Int
```

`abort` is how a program gives up, with a message. It is an effect, so a
function that may give up says so in its type, and code that would rather
carry on can handle it. The prelude declares its message at `[1]`, so a
handler has to do something with it.

```idris
> half : Int -> Int ! Abort
half n
  | n % 2 == 0 = n / 2
  | otherwise = abort "odd"

half : Int -> Int ! Abort
> handle half 7 with
  abort m k -> let _ = writeError m in 0

0 : Int
```

Unhandled, it writes its message to standard error and exits with status 1.

A program with a `main` and no expression of its own runs `main ()`.
`main` takes `()` and gives `()`, and may have at most the effects in
`Eff`: `main : () -> () ! Eff`. Leave its signature off, and its effects
are inferred, and then held to that. `main` is a function, and has its
effects when it is called: one whose own value has effects to be worked
out (`main : (() -> () ! Eff) ! Abort`, an `if` that gives a function or
aborts) is an error, so do that work inside it. Anything else is an error
too, found before the program runs:

```idris
> effect Ask where
  ask : () -> Int

Ask : Effect
ask : () -> Int ! Ask
> main : () -> () ! Eff
main () = println (ask ())

Error: effects not allowed
   │ ╰── this has the effects {Console, Ask}, but its type allows {Div, Console, Stdin, Abort, Fs, Log, Net, Process, Random, Entropy, Mut, Test, Terminal, Thread, Time}
```

A file with a `main` is run with `idyll run Hello.idl`; what comes after
`--` on that command line is what `args ()` gives it (and `argv ()`, as an
array), and `exit n` becomes its exit code. In a package it compiles the same
way as any other program (see [Compiling to native
code](#compiling-to-native-code)), and the compiled program does what `main`
does, and prints nothing more.

```idris
main : () -> () ! Eff
main () =
  case readLine () of
    Just name -> let _ = writeOutput "hello, " in writeLine name
    Nothing -> writeLine "hello, whoever you are"
```

In the REPL, defining `main` doesn't run it; `main ()` does.

### Secure randomness

`Random` is for dice, shuffles and simulations: a handler can answer it,
and `Std.Random.withSeed` does, which is what makes code that rolls dice
testable. Keys, nonces, salts and session tokens want bytes that nothing
can make repeat, so they come from an effect of their own, `Entropy`,
whose one operation, `secureBytes n`, is `n` bytes from the operating
system's secure generator (`getrandom` on Linux and Android,
`getentropy` on macOS, `BCryptGenRandom` on Windows). No handler of
`Random` sees it, so `withSeed` leaves it alone. `Std.Random` has
`secureToken n` (`n` bytes as `2 * n` lower-case hex digits),
`secureInt ()` (any `Int`) and `secureBetween lo hi` (from `lo` up to but
not including `hi`, every one equally likely) over it:

```idris
use Std.Random (secureToken)

main : () -> () ! Eff
main () = writeLine (secureToken 32)
```

`Entropy` is in `Eff` and in `Runtime`, so `main` and a thread may
perform it. The runtime stops the program for a negative count, a count
past a mebibyte (1048576), or a system that cannot answer, rather than go
on with a guessable secret.

It is an effect like any other, so a handler can still answer it, which
is how a test of code that makes keys repeats itself. What the handler
answers is what every secret beneath it is made of, so never handle it
outside a test.

```idris
use Std.Random (secureToken)
use Std.Bytes as Bytes

-- "4142", every time
fixed : () -> String
fixed () = handle secureToken 2 with secureBytes n k -> k (Bytes.fromString "AB")
```

### Threads

`Std.Thread` has the runtimes' green threads, and `Std.Stm` their
transactions. A thread is cheap, a small heap of its own, and the runtime
runs them on every core:

```idris
use Std.Thread as Thread
use Std.Stm as Stm

produce : Channel Int -> Int -> Int -> () ! Thread
produce ch i n
  | i >= n = ()
  | otherwise = let _ = Thread.send ch i in produce ch (i + 1) n

main : () -> () ! Eff
main () =
  let ch = Thread.newChannel ()
      _ = Thread.spawn (\u -> produce ch 0 10)
      total = Stm.newNow 0
      add i = Stm.atomically (\u -> Stm.modify total (\x -> x + i))
      _ = Thread.parMap add #[1, 2, 3]
  in println (Thread.receive ch + Stm.readNow total)
```

Threads share nothing mutable: what reaches another thread (the function
it was started with and what that captures, a message, an answer) is a
copy. So what is sent is unrestricted, `[]`: a linear value, a mutable
array, is never sent, and a `Ref` that would cross is refused when the
program runs. A `Task a`, a `Channel a` and a `TVar a` are the runtime's
handles, and may be shared freely.

What a spawned function may do is in its type: it starts with no
handlers, so it has at most `Eff`, the effects the runtime answers itself
(`Runtime`) and `abort`, which fails the thread. One of the spawning
thread's own handlers it cannot reach, and that is a type error; an effect
it handles itself it may use. A transaction, `atomically`'s argument, has
only `Stm`: it cannot print or spawn, and so it can be run again when it
collides with another, without anyone telling. `retry` waits for what it
read to change, and `orElse` tries another transaction instead.

A thread that fails (an `abort`, a division by zero) ends there, and
`await` of it fails with the same message. `cancel` asks a thread to stop:
it fails with `"cancelled"` at its next operation the runtime answers, at
once if it is waiting in one, and a pure loop is ended a little later.
What a thread said to do on the way out still runs. `bracket acquire
release act` puts `release` on the thread's release stack, and runs it
when `act` returns, or when the thread ends without its having, however it
ends; `finally` is the same with nothing acquired, and `defer` puts one
there until the bracket around it ends. Releases run newest first, and do
only what the runtime answers. `race f g` runs both on threads of their
own, answers `Left` or `Right` of whichever ends first and cancels the
other, and `timeout ms act` gives up on `act` after `ms` milliseconds:

```idris
use Std.Thread as Thread

-- the log file is removed however the work ends: done, failed or cancelled
work : String -> Int ! Runtime
work path =
  Thread.bracket
    (\u -> writeString path "started")
    (\r -> let _ = removeFile path in ())
    (\r -> 6 * 7)

main : () -> () ! Eff
main () =
  let t = Thread.spawn (\u -> work "work.log")
  in case Thread.timeout 1000 (\u -> Thread.await t) of
    Just n -> println n
    Nothing -> writeLine "too slow"
```

An `abort` in the program's first thread runs its releases too, before
the program stops.

A handler cannot go to another thread (its clauses are code over its own
thread's heap, and a continuation is a piece of the thread that captured
it), but a thread can ask the one that started it to do the work. Started
with `spawnHosted`, it is a *guest* of a *host*, and what it asks for with
`remote` the host performs, with the handlers around it where it waits in
`awaitHosted` (`parMapHosted` does both, for each element of a list).
`Log.forward`, `State.forward` and `Yield.forward` are
handlers that turn a guest's operations into such requests, and one for an
effect of your own is a clause per operation:

```idris
use Std.Thread as Thread
use Std.Thread (Remote)
use Std.Log as Log
use Std.Collections.List (sum, length)

effect Ask where
  ask : () -> Int

forwardAsk : Remote {Ask | e} -> (() -> a ! {Ask | r}) -> a ! {Thread | r}
forwardAsk p body = handle body () with ask _ k -> k (Thread.remote p ask)

work : Int -> Int ! {Ask, Log}
work n = let _ = Log.info ("asked for " ++ showInt n) in n * ask ()

-- each element on a guest of this thread, which answers its asks and
-- says its lines
asked : () -> List Int ! {Log, Thread}
asked () =
  let guest = \p n -> Log.forward p (\u -> forwardAsk p (\v -> work n))
  in handle Thread.parMapHosted guest #[1, 2, 3] with ask _ k -> k 2

main : () -> () ! Eff
main () = case Log.captured asked of (xs, said) -> println (sum xs + length said)
```

`Remote {Ask | e}` is what may perform `Ask`, and maybe more, so forwarders
for different effects are used together on one guest. A host performs
requests one at a time, in the order they come, and a guest waits for each
answer, so its own operations happen in its order. A state is the host's,
one for every guest; a `get` and a `put` are two requests, and another
guest's may come between them, so a change that must not be split is asked
for whole: `Thread.remote p (\u -> State.modify f)`. What is asked and
answered crosses threads, so it is unrestricted, as anything sent is: an
operation that takes its argument at `[1]`, as `writeOutput` does its string, is
not forwarded (`Log`'s message is unrestricted, so that it can be). A guest
goes on once from where it asked, so an effect with an `@many` operation,
kind `Effect []`, has no host. If the host's handler does not resume, as an
exception's does not, the guest waits for good: handle such an effect in the
guest. A guest that fails, an `abort` in it too, fails `awaitHosted` with
the same message.

## Modules and packages

### A package

A program bigger than one file is a *package*: a directory with a `src/`,
and optionally an `Idyll.toml` saying what it is called.

```
App/
  Idyll.toml
  src/
    Main.idl
    Syntax.idl
    Geometry/
      Shapes.idl
```

```
[package]
name = "App"
version = "0.1.0"
```

`src/Main.idl` (or `src/Lib.idl`, for a library) is the *root* module, and
every other file is a module named by its path: `src/Syntax.idl` is
`Syntax`, and `src/Geometry/Shapes.idl` is `Geometry.Shapes`. Each is a
name in a `use` path, so module files and directories are PascalCase; a
lower-case one is an error that says what to rename it to. Without an
`Idyll.toml`, the package is named after its directory. Inside a git
repository the package's directory is PascalCase as well (`examples/MiniML`,
not `examples/miniml`), and a lower-case one is an error that names the
package to rename it after; the top of a checkout, whatever `git clone`
called it, is left alone. The one name it
can't have is `Std`, the standard library's, which every package has.
A package has one root: one with both `Main.idl` and `Lib.idl` is an
error, so a library with a command line keeps its `main` in `Lib.idl`.
`idyll run App` builds and runs a package (its root's `main`), as `idyll
run Hello.idl` does a single file, which is a package of one module (see
[Building and running](#building-and-running-idyll)). Any of these files
may be a Markdown one with its code in cells, `Syntax.lidl` (see
[Literate modules](#literate-modules-and-notebooks)).

### Modules are namespaces

A package's modules may mention each other, even one that mentions them
back. But each module is a namespace of its own: a sibling's names arrive
through a `use`, never for free.

Modules that import each other, in a circle or not, are checked together,
as one *part* of the package (a strongly connected component of its
imports); the parts are checked one after another, each against the ones
it imports, so a build that finds a part's modules and what it imports
unchanged reads it back rather than checking it again. An instance of a
trait is found wherever its module is imported, directly or through
others.

```idris
-- src/Syntax.idl
@pub(pkg)
data Expr = Lit Int | Add Expr Expr
```

```idris
-- src/Eval.idl
use App.Syntax (Expr)

@pub(pkg)
eval : Expr -> Int
eval (Expr.Lit n) = n
eval (Expr.Add a b) = eval a + eval b
```

```idris
-- src/Main.idl
use App.Syntax (Expr)
use Eval (eval)

main () = println (eval (Expr.Add (Expr.Lit 40) (Expr.Lit 2)))
```

A path starts with the package's own name, `App.Syntax`, or just as well
without it, `Syntax`: the root's children are in scope by name. The
package's name on its own is the root module, for a child that wants
something the root declares.

A module can also be written inside another's file, indented under
`module M where`, which saves a file for something small. It is the module
`M` under the file's, exactly as if it were `src/M.idl` beside it (or
`src/Outer/M.idl`, inside `src/Outer.idl`), so it is a namespace of its own
too, and may have modules inside it in turn:

```idris
module Shapes where
  use Shape.*

  data Shape = Circle Int | Square Int

  area : Shape -> Int
  area (Circle r) = 3 * r * r
  area (Square w) = w * w

use Shapes (Shape, area)
use Shapes.Shape.*

area (Circle 2)
```

Only the root module's last line may be an expression, so one inside a
file has none, and its name may not be one the package has already.

### `use`

| Form | What it brings |
| --- | --- |
| `use M` | every name `M` gives, unqualified; constructors stay under their types |
| `use M as C` | `C.x` for each, and nothing unqualified |
| `use M (a, T)` | just those, unqualified |
| `use M as C (a)` | both |
| `use M.T` | the type `T`, its constructors written `T.K` |
| `use M.T (K)`, `use T (K)` | those constructors of `T`, bare |
| `use M.T.*`, `use T.*` | every constructor of `T`, bare |

A name can also be written in full with no `use` at all,
`App.Geometry.Shapes.area`. Naming an effect in a `use` brings its
operations too. What a `use` brings is for the module it is written in:
the next module says what it wants for itself.

A constructor lives under its type in every module, including the one
that declares it (see [Data types](#data-types)), which is why a
single-file program says `use T.*` after declaring `T`.

A module is often named for the type it gives: `src/Options.idl` with
`record Options = { width : Int, height : Int }`. There `Options.x` is
what the module gives by the name `x`, as any path through a module is;
and where the module gives nothing by that name, it is the constructor or
field `x` of its type `Options`. So after `use Options`, or `use Options
(Options)`, `Options.width o` reads the field and `Shape.Circle 2` (of a
module `Shape` giving `data Shape = Circle Int | ..`) is the constructor,
as they would be through the type; `Baler.Options.width`, from a package
`Baler`, too. `Options.Options` is the module's `Options`, the type: the
record's constructor, of the same name, is `Options { .. }` or the bare
`Options`.

### One name, several meanings

A module's own names and the names its `use`s bring are one layer. Two
things of one name there are not a clash: the name is *overloaded*, and
which one it means is chosen by type, wherever it is used.

```idris
use Maybe.*
use Box.*
use Std.Collections.List (length)
use Std.Collections.Array (length)

data Box = Just Int | Empty

unbox : Box -> Int
unbox (Just n) = n
unbox Empty = 0

-- Box's `Just`, a list's length and an array's: (3, 2, 3)
(unbox (Just 3), length #[1, 2], length #[4; 5; 6])
```

A name is chosen by the type wanted where it is used, a constructor in a
pattern by the type of what it is matched against, and names whose choices
hang on each other, as in `length (Just 5)`, are chosen together. When the
use alone cannot say, the rest of the definition can: in `let b = Just 7 in
unbox b`, it is `unbox` that says which `Just` `b` is. A top-level
definition settles its own names, though: `v = Just 7` is ambiguous,
whatever uses `v` later, until its signature says which.

If no meaning fits, or more than one still does once the definition is
checked, the error lists them all, with their types and where each is
from. Say which with a type annotation, or write the name in full, as
`Box.Just` or `Std.Collections.Array.length`. Inside a function, two
meanings that are both polymorphic, as the two `length`s are, are not told
apart yet: there, write the name in full.

A local name shadows rather than overloads, and so does a name of your own
the prelude also has: defining your own `map` doesn't make every `map` a
question. Defining one name twice in one module is still an error.

### Visibility

Nothing is visible outside its module until it says so:

| Written | Seen by |
| --- | --- |
| nothing | its own module, and the modules inside it |
| `@pub(super)` | and its parent module's subtree |
| `@pub(pkg)` | and every module of the package |
| `@pub` | and anyone who depends on the package |

The attribute goes on the line before the declaration: a data type, a
record, a trait, an effect, a signature (or the first equation, for a
definition without one). (It may share the declaration's line, `@pub data
T = ..`, but its own line is the style.) A type's constructors and fields
are exactly as visible as the type, a trait's methods as the trait, and an
effect's operations as the effect.

A package that never mentions visibility has none: every module sees all
of every other, which keeps small programs free of annotations. The
moment one declaration is marked, the rules apply to all of them.

`@pub use` gives a name on to whoever uses this module, which is how a
library's root gathers its surface from its modules:

```idris
-- src/Lib.idl
@pub use App.Syntax (Expr)
@pub use Syntax.Expr.*
@pub use Eval (eval)
```

A plain `use` keeps what it brings to itself.

### Building and running: `idyll`

The `idyll` command builds packages the way cargo builds crates:

```sh
idyll new Hello           # Idyll.toml and src/Main.idl, which runs
cd Hello
idyll run                 # build it, then run its main
idyll build               # just build it
idyll run -- a b          # with arguments, for args ()
```

```
   Compiling Hello v0.1.0 (/home/me/Hello)
    Lowering Hello to Cut
    Finished `debug` profile [glade] in 0.02s
     Running `Hello`
Hello, world!
```

`idyll run` runs the root module's `main`, or prints the value of its
trailing expression, as the REPL would. (`idyll init` makes the package in
a directory that is there already.)

A package that compiled with no errors is kept, compiled, under `target/`
(with its warnings, which are said again when it is read back); the next
build reads it back instead of compiling it again, as long as nothing it
was compiled from has changed (its sources, the files it embeds, the
packages it depends on, the compiler). Editing a dependency recompiles it
and what depends on it, and nothing else. The program lowered to Cut is
kept too, and so is what Glade compiles that to: a run of a program nothing
of which has changed lowers and compiles nothing, and starts at once.
`IDYLL_INCREMENTAL=0` keeps nothing, for ruling all of this out when
something looks wrong, and `idyll clean` removes `target/`.

A build writes only in a `target/` that is a directory of the package's own.
Where `target` is a link, or a directory in it is, nothing is kept through
it (and a build says so), and no executable is built there: a package from
someone else could otherwise have files written wherever its link leads.

Packages that do not depend on each other compile at the same time, one per
core: a package is handed to a thread as soon as everything it depends on
is compiled. Inside a package, its parts (the modules that import each
other in a circle, together) are checked one after another, unless the
manifest at the root of the build says otherwise:

```toml
[build]
jobs = 4                 # packages compiled at once (default: one per core)
parallel-parts = true    # each part of a package on a thread of its own
```

`IDYLL_JOBS` and `IDYLL_PARALLEL_PARTS` say the same and win over the
manifest, and `-j N` and `--parallel-parts` on `idyll build`, `run` and
`test` win over both; `-j 1` compiles one package at a time. Neither
changes what is built: each package names its things from a slot of its
own, whichever finishes first. `--timings` (or `IDYLL_TIMINGS=1`, or
`timings = true` under `[build]`) says, once the build is done, how long
it took and how long each package it compiled did, the slowest first:

```
     Timings 8 packages compiled in 1.33s, 3.77s of compiling, up to 4 at once
                1.08s  Scythe v0.3.0
                0.89s  Nettle v0.2.1
                ...
```

### Formatting and linting

`idyll fmt` sets a package's sources out, in place (`--check` changes
nothing and fails if one is not set out, which is what CI wants). It never
changes what a program means: a string, holes and all, and a macro's call
are kept as they were written, and what it writes is read again and has to
be the same tokens; an item it could not set out so is kept as it is.

`idyll lint` points out what the formatter can't change, the shapes the
[style guide](docs/STYLE.md) asks you to write another way. Given

```idris
sign : Int -> Int
sign n = if n < 0 then -1 else if n == 0 then 0 else 1
```

it says ``this `if` chain reads better as guards [guards]``, and `idyll
lint --fix` makes the fixes that can't change what the program does:

```idris
sign : Int -> Int
sign n
  | n < 0 = -1
  | n == 0 = 0
  | otherwise = 1
```

A rule is turned off for a package in its `Idyll.toml` (`[lint]`, `allow =
["guards"]`) and for one declaration with `@allow("guards")` above it.
[docs/LINT.md](docs/LINT.md) has the rules.

### Editors and the debugger

`idyll lsp` is a language server, and `idyll dap` a debugger, for any editor
that speaks their protocols. The VS Code extension
([editors/vscode](editors/vscode/README.md)) starts both: errors and lints
as you type, the type of what is under the cursor, completion (after `x
|>`, of what `x` can be piped into), definitions, uses and renames across a
package, `idyll fmt` on save, and a **▶ Test** link above each test. F5
debugs the open file's package, with breakpoints, steps, the call stack and
each local with its Idyll type, and the **▶ Debug** link above a function
debugs that function alone, with arguments typed in.

The same answers come at a shell: `idyll names FILE` lists every name in a
file with its type and how often it is used, and `idyll rename` renames the
one at a byte of it, `--write` making the edits:

```sh
idyll rename src/Main.idl --at 0 --to signum --write
```

[docs/EDITOR.md](docs/EDITOR.md) says what each answers, and
[docs/DEBUGGER.md](docs/DEBUGGER.md) how the debugger works.

### Literate modules and notebooks

A module may be a Markdown document, `Doubles.lidl`, with its code in cells
fenced as `idyll`. The rest is prose, which the compiler skips. It is built,
run, formatted and edited as an `.idl` file is (`idyll lint` doesn't read
one yet):

````markdown
# Doubles

Twice any number:

```idyll
double : Int -> Int
double n = n * 2
```

```idyll eval
double 21
```
````

`idyll notebook Doubles.lidl` opens it full-screen in the terminal as a
notebook, where an `idyll eval` cell is run (`Space r`) and what it came to
is written under it; anywhere else that cell is only text. `idyll` alone
opens the notebooks' start screen. See
[docs/LITERATE.md](docs/LITERATE.md) and
[docs/NOTEBOOK.md](docs/NOTEBOOK.md).

### Embedding a file: `includeStr`

`includeStr "path"` is the text of that file, read while the program is
compiled and left in it as a string. Nothing is read when the program
runs, so the file need not be anywhere then.

```idris
licence : String
licence = includeStr "LICENSE"

grammar : String
grammar = includeStr "grammar/idyll.ebnf"
```

The path is taken **beside the file that wrote it**, as an editor would
read it: `src/Main.idl` saying `"note.txt"` means `src/note.txt`, whatever
directory the build was started in (an entry of the REPL's, which has no
file, means the directory the REPL was started in). It has to be a file of
the module's own package (the folder with its `Idyll.toml`), or, for a file
of no package, of that file's folder, once every link is followed: a package
you build, or depend on, can't read the files around it, even in the same
git repository. Std's own sources are the one exception, as every build has
them anyway.

It is read before the program exists, so the path has to be written out:
a name, however constant it looks, is a value the program computes, and
`includeStr place` is an error, as is `includeStr` given nothing. A file
that is not there is an error too, which says which path it looked for.

The file is an input of the build. Editing it compiles the package again,
and what depends on it, though no `.idl` file changed: a compiled package
records what it embedded, and is only read back while those files still
read the same.

`includeStr` is not a binding, so a definition of your own by that name,
at the top level or a local one, simply wins, as it would over anything
else in scope.

### Profiles: Glade and Silo

A build has a *profile*: `--debug` (the default) or `--release`. Either
way the program is lowered to Cut and handed to Idyll's runtimes. Debug
runs it on Glade, the bytecode VM, which starts at once. Release builds
it with Silo into an executable under `target/release/native/`, and runs
that. A lone file, which has no `target/` to put an executable in, runs on
Glade instead, with a warning. A package's `Idyll.toml` can change what a
profile means, and a flag (`--backend glade`, `--silo`) wins over both:

```toml
[profile.release]
backend = "glade"        # or "silo"
```

`idyll build --emit cut` writes the program as Cut under `target/`.

### Profiling: where a program spends itself

`idyll run --profile-to FILE` runs the program on Glade, which samples
where it is as it runs, and writes **folded stacks**: one line for each
stack it saw, outermost frame first, frames separated by `;`, then how
often. `flamegraph.pl` and speedscope both draw them, and they read well
enough on their own:

```sh
idyll run --profile-to out.folded
flamegraph.pl out.folded > out.svg
```

```text
(halt);idyll:Main/"#entry";idyll:App@0.1.0/longest 278
(halt);idyll:Main/"#entry";idyll:App@0.1.0/fib;idyll:App@0.1.0/fib 4
```

It samples time, 1000 times a second; `--sample-hz` says how often, and
`--sample-every N` samples every `N` block entries instead, a profile of
work that is the same from run to run. Silo's executables have no sampler,
so a release build is profiled on Glade too, and says so. A package can ask
for every run to be sampled, into `target/<profile>/profile.folded`:

```toml
[profile.debug]
profile = true
```

### Profile-guided release builds

A release build is compiled before anything has run, so it cannot know
which way a branch goes most or which calls are made most; a run can.
`idyll run --release --train` builds the program counted, runs it (with
any arguments after `--`, so give it a run like the ones that matter), and
keeps what it did in `target/release/pgo.profdata`. Every release build of
the package after that is guided by it -- clang lays out, inlines and splits
hot code from cold by the counts -- and says so (`Guided by …`). Train again
after the program changes: a profile of an older build still guides the
functions that have not changed, and leaves the rest unguided. Delete the
file to build unguided again. How much it gains depends on the program: a
tight numeric loop has little to guide, a large program full of branches
more. Silo's `docs/SILO.md` says how it works.

### Dependencies

A package names what it depends on in `[dependencies]`, by the name its
`use` lines will call it:

```toml
[dependencies]
Util = { path = "../Util" }
Json = { git = "https://github.com/someone/idyll-json", version = "1.2.0" }
Text = { git = "https://github.com/someone/text", tag = "v0.3.0" }
Edge = { git = "https://github.com/someone/edge", branch = "main" }
Pin  = { git = "https://github.com/someone/pin", rev = "a1b2c3d4…" }
```

`version = "1.2.0"` takes the newest release (a tag `v1.2.3` or `1.2.3`)
that does not break 1.2.0: anything below 2.0.0. Everything in a build that
can share one release does; only requirements that cannot meet (`1.4.0`
beside `2.0.0`) give two copies, and two copies of a package declare two
different types. `idyll add owner/name` (or a URL, or a directory) fetches
a package and writes the line for you, with `--tag`, `--branch`, `--rev`
or `--rename`.

```idris
use Json (parse)
use Util as U
```

A dependency's modules are reached through its name: `use Json (parse)`,
`Json.Value.Null`, `use Json.Value.*`. Only what it makes `@pub` crosses,
and the packages a dependency depends on are its own business: to use one,
depend on it. Packages may not depend on each other in a circle. Each
package is checked against the *compiled* packages it depends on, never
their source: including the bodies of their definitions, so that another
package's function computes in your types as your own would.

### The lockfile

The first build resolves each git dependency to a commit and writes it to
`Idyll.lock`, beside the manifest (a package with none has no lockfile,
there being nothing to pin). Every build after that uses those commits,
whatever the branch or tag has moved to since; commit the file, and a build
on another machine is the build you tested. It fetches nothing for a
`branch`, a `tag` or a `rev` once it is pinned; for a `version` it still
asks the repository which releases there are, unless given `--offline`.
`idyll update` moves dependencies forward to what their references name now
(`idyll update Json` just that one, `--dry-run` to see what would change).
Fetched repositories are kept in `~/.idyll/git`
(`IDYLL_HOME` moves it), and the standard library, checked once, in
`~/.idyll/cache`. `--offline` never fetches; `--locked` refuses any
build that would change the lockfile, which is what CI wants.

### Workspaces

Several packages can share one root manifest, one `target/`, one lockfile
and one set of profiles:

```toml
[workspace]
members = ["App", "libs/*"]

[workspace.package]
version = "0.3.0"

[workspace.dependencies]
Json = { git = "https://github.com/someone/idyll-json", version = "1.2.0" }
```

A member takes what the workspace says with `version.workspace = true` and
`Json = { workspace = true }`. `idyll init --workspace` makes one, and
`idyll init` inside it adds a member. At the root, `idyll build` builds the
`default-members` (or every member); `-p App` picks one, `--workspace`
all, `--exclude` leaves some out. A package compiled for one member is
reused by the next.

### Tests: `idyll test`

`@test` on a definition's signature makes it a test: a `() -> ()` with at
most the effects the runtime handles, as `main` is. A test fails by
performing `Test`'s `fail`, which `Std.Test`'s assertions do, so a failure
five calls down still stops it and still says what it was:

```idris
use Std.Test (assertEq)

@test
addsUp : () -> () ! Test
addsUp () = assertEq (1 + 2) 3 "sums"
```

`idyll test` builds the package and runs every test in it, in every
module, each in a process of its own and several at a time, so that one
stopped by an error (a division by zero) fails alone. What a test printed
is shown only if it failed, and `idyll test` fails if any did:

```
$ idyll test
running 3 tests
test addsUp ... ok
test breaks ... FAILED
test Maths.doubles ... ok

failures:

---- breaks ----
doubling: expected 5, got 4

test result: FAILED. 2 passed; 1 failed
```

A test is named `Module.test` (a bare `test` in the root module), and
`idyll test doubl` runs those whose name contains `doubl`; `--exact` only
the one named so. `idyll test --release` runs them as native code. `idyll
build` and `idyll run` leave the tests alone.

### Conditional compilation: `@cfg`

`@cfg(condition)` on a declaration compiles it only where the condition
holds, as `#[cfg]` does in Rust. Where it does not, the declaration is gone
before the compiler looks at anything else: it is not checked, and nothing
can name it. So two definitions of one name are fine, as long as no build
keeps both. Like `@pub`, it goes on the line before a definition's
signature (or its first equation, for one without), and is the whole
definition's:

```idris
@cfg(windows)
newline : String
newline = "\r\n"

@cfg(not(windows))
newline : String
newline = "\n"

@cfg(feature = "fancy")
greet : String -> String
greet name = "** Hello, " ++ name ++ "! **"

@cfg(not(feature = "fancy"))
greet : String -> String
greet name = "Hello, " ++ name ++ "."

@cfg(debug)
log : String -> () ! Console
log msg = writeLine ("[debug] " ++ msg)

@cfg(release)
log : String -> () ! Console
log msg = ()

main : () -> () ! Console
main () = let _ = log "starting" in writeOutput (greet "Ann" ++ newline)
```

`idyll run` prints `[debug] starting` and then `Hello, Ann.`; `idyll run
--cfg feature=fancy` prints `** Hello, Ann! **` instead; and `idyll run
--release` leaves the log line out.

The conditions a build knows:

| Condition | Holds when |
| --- | --- |
| `os = "linux"`, `"macos"`, `"windows"`, `"android"`, `"ios"` | the program is built for that system (`--target` says which) |
| `arch = "x86_64"`, `"aarch64"` | ...for that processor |
| `family = "unix"`, `"windows"`, or bare `unix` / `windows` | ...for that family of systems |
| `profile = "debug"`, `"release"`, or bare `debug` / `release` | the build's profile |
| `backend = "glade"`, `"silo"` | which of Idyll's runtimes runs it |
| bare `test` | `idyll test` is building the package |
| `feature = "name"` | the package is built with that feature of its own |
| any other name, or `name = "value"` | the build turned that flag on |

`all(..)`, `any(..)` and `not(..)` combine them, and several `@cfg`s on one
declaration must all hold: `@cfg(all(unix, not(test)))`.

**Flags** are yours to name. Turn one on with `--cfg fast` or `--cfg
feature=gpu` (repeat `--cfg` for more), on `idyll build`, `run` and
`test`, or for a profile in `Idyll.toml`:

```toml
[profile.release]
cfg = "fast, feature=gpu"
```

A flag nobody turned on is simply off. A built-in name given a value it
can never have, like `os = "linx"`, is an error that says what it can be,
so a typo there cannot quietly turn code off; so is a built-in name with no
value, a bare `os`.

**Features** are the flags a package offers those that build it, as
Cargo's are. `Idyll.toml` names them under `[features]`; each lists the
other features of the package it turns on with it, and `default` the ones
that are on unless a build says not:

```toml
[features]
default = ["round"]
round = []
fancy = ["round"]     # `fancy` turns `round` on too
```

In the package's source a feature is asked about as `@cfg(feature =
"fancy")`. The command line turns on features of the package it builds,
and a package says which of a dependency's it wants:

```sh
idyll run --features fancy,loud     # these, and the defaults
idyll run --no-default-features     # nothing but what is named
idyll run --all-features            # every one the package has
```

```toml
[dependencies]
Shapes = { path = "../Shapes", features = ["fancy"], default-features = false }
```

A feature is on for a package when anything in the build asks for it: two
packages that depend on `Shapes` get one `Shapes`, built with what both
asked for. So a feature should add, and never take away. A name the
package's `[features]` does not have is an error that lists the ones it
has; `--cfg feature=gpu` still turns a flag on everywhere without declaring
it. A package's flags and features are part of what its build is known
by, so changing one compiles the package again.

`@cfg` goes on any top-level declaration (a definition, `data`, `record`,
`trait`, `instance`, `effect`, `use`, a `@test`), on the fields of a
record, the constructors of a data type and the operations of an effect:

```idris
record Settings = {
  name : String,
  @cfg(windows)
  registryKey : String,
}

data Mode
  = Plain
  | @cfg(fast) Turbo
```

and on a `module M where`, which leaves the whole module out. That is where
a package's test-only code goes, like Rust's `#[cfg(test)] mod tests`:

```idris
@cfg(test)
module Tests where
  use Std.Test (assertEq)

  @test
  doubles : () -> () ! Test
  doubles () = assertEq (2 * 21) 42 "forty-two"
```

`test` holds only for the package `idyll test` is testing, not for what it
depends on. The standard library sees only the platform (`os`, `arch`,
`family`): it is compiled once for every profile and flag.

A constructor's `@cfg` may stand before or after the attributes a derive
reads (`| @token("+") @cfg(fast) Plus`, docs/ELAB.md), and a constructor
left out takes them with it. Macros (docs/MACROS.md) are expanded before
any condition is read: what a macro writes may carry `@cfg`s, but a `@cfg`
on a `macro name where` is an error, and a macro called inside a
declaration that is left out still runs.

### Macros

A macro is called with a `!` right after its name and a bracketed run of
tokens, `maxOf!(3, 5)`, and what it writes takes the call's place before
anything is parsed. The simplest is declared by its rules, tried in order,
in the package that uses it:

```idris
use Std.Num.Int (max)

macro maxOf where
  ($x:term) => $x
  ($x:term, $($rest:term),*) => max ($x) maxOf!($($rest),*)

maxOf!(3, 1 + 6, 5)
```

is `7`. What stands for a piece is put in as it was written, so `$x` is in
parentheses here. A macro can also be a function in Idyll from tokens to
tokens, in a package yours depends on, and so read a language of its own;
and a function in Idyll can be a `@derive`. See
[docs/MACROS.md](docs/MACROS.md) and [docs/ELAB.md](docs/ELAB.md). What
either writes is checked like code written by hand.

### Calling C, and being called

`Std.Ffi` opens a C library and calls its functions (`open`, `function`,
`callInt`, `callFloat`, ...). Nothing checks that a call fits the function.
The other way round, `@export` makes a function one that C can call, by its
own name or the one given:

```idris
-- src/Lib.idl
@export
twice : Int32 -> Int32
twice n = n * 2

@export(sum_of_squares)
squares : Float -> Float -> Float
squares x y = x * x + y * y
```

What it takes and answers are numbers, `Bool`, `Char` or `()`. A package
with exports is built into a library, not an executable: `idyll build
--release --target x86_64-unknown-linux-gnu` writes `libName.so` under
`target/release/` and prints its path. `--target` also names other systems,
phones among them, for an app to carry; [docs/MOBILE.md](docs/MOBILE.md)
says what that needs.

## The standard library

Every package has Idyll's standard library, `Std`, with no
`[dependencies]` line, and so do a lone file and the REPL. None of it but
the prelude is in scope until a `use` brings it, so a program's own `map`
or `Nat` never clashes with its; or a name can be written in full,
`Std.Collections.List.map`. Its source is in `lib/Std/src/`, one module
to a file, and the compiler carries it, so there is nothing to install.

The **prelude** is the module `Std.Prelude`, whose names every module has
with no `use`. It defines nothing: each line of it is a `@pub use` of
another module of Std, where the name is defined (`Maybe` in `Std.Maybe`,
`writeOutput` in `Std.Console`), so going to a name's definition lands beside
what works on it.

| Module | What it has |
| --- | --- |
| `Std.Function` | `id`, `const`, `flip`, `compose`, `apply`, `twice`, `iterate` |
| `Std.Bool` | `not`, `and`, `or`, `xor`, `implies`, `show` |
| `Std.Ordering` | `Ordering` (`Less`, `Equal`, `Greater`), `invert`, `andThen` |
| `Std.Cmp` | `Ord` (for `Int`, `Char`, `String` and each integer width), `min`, `max`, `clamp`; comparing by a function passed along: `minBy`, `maxBy`, `clampBy`, `comparing`, `reversed`, `thenBy`, `lexicographic` |
| `Std.Ops` | the operators' traits: `Add` (`+`), `Sub` (`-`), `Mul` (`*`), `Divide` (`/`), `Rem` (`%`) |
| `Std.Display`, `Std.Debug` | the traits of `display` and `debug`, a value as text |
| `Std.Num` | `Num`, the trait of every number type (`+`, `-` and `*`), `Integer` and `Floating`, those of the integer and the float types, and conversions: `toInt`, `toFloat`, `fromInt`, `floor`, ... |
| `Std.Num.Sized` | `Int8` to `UInt64` and `Float32`: their operations and instances |
| `Std.Num.Int` | `abs`, `max`, `min`, `compare`, `pow`, `gcd`, `isEven`, `show`, ... (the other widths' `min` and `max` are `Std.Cmp`'s) |
| `Std.Num.Nat` | `Nat` (`Z`, `S`), arithmetic (`-` stops at zero), `fromInt`, `toInt`, and proofs: `plusZero`, `plusSucc`, `plusComm`, `plusAssoc`, `minusIs`, `timesIs`, `decEq` |
| `Std.Num.Bits` | `Bits a`, the bit operations at each integer width: `bitAnd`, `bitOr`, `bitXor`, `bitNot`, `shl`, `shr` (arithmetic), `ushr` (logical), `popCount`; and on `Int`, `bit`, `lowMask`, `testBit`, `setBit`, `clearBit`, `flipBit` |
| `Std.Hash` | `Hash a`, `hash : a -> Int` as the runtimes hash (numbers, `String`, `Char`, `Bool`, lists, `Maybe`, `Result`, pairs), and `combine`; Std's collections (`Array`, `Vector`, `Map`, `Set`, `HashMap`, `Tree`) and `Either` have theirs beside them, with `==` and `debug`, where their elements do |
| `Std.Num.Fin` | `Fin n`, the naturals below `n` (`FZ`, `FS`), `toNat`, `weaken`, `min`, `max`, `last`, `fromNat`, `enumerate` |
| `Std.Eq` | `Eq x y` with its one proof `Refl`; `sym`, `trans`, `cong`, `cong2`, `subst` |
| `Std.Void` | `Void`, `absurd`, and `neg p`, which is `p -> Void` |
| `Std.Dec` | `Dec p`: `Yes` with a proof of `p`, or `No` with a proof there is none |
| `Std.Maybe`, `Std.Result` | `Maybe a` and `Result e a`, and `map`, `andThen`, `withDefault` of each; `Std.Maybe`'s `orElse`, `forEach`, `toList`, `toResult`, ...; `Std.Result`'s `mapErr`, `fold`, `isOk`, `toMaybe`, ... |
| `Std.Either` | `Either a b` (`Left`, `Right`), `either`, `mapLeft`, `bimap`, `lefts`, `rights`, `partitionEithers`, ... |
| `Std.Tuple` | `Pair a b`, which [tuples](#tuples) are, and on it `pair`, `fst`, `snd`, `swap`, `mapFst`, `curry`, `uncurry`, ... |
| `Std.Num.Float` | from the four operations: `pi`, `tau`, `abs`, `ceil`, `round`, `isNaN`, `isFinite`, `min` and `max` (IEEE 754's `minimumNumber` and `maximumNumber`: a number over a NaN, `-0.0` below `0.0`), `sqrt`, `sin`, `cos`, `tan`, `atan`, `atan2`, `hypot`, `asin`, `acos`, `exp`, `ln`, `pow` |
| `Std.Num.BigInt` | `BigInt`, an integer as large as memory allows, which never wraps: `fromInt`, `fromString`, `fromHex`, `fromStringRadix`, `show`, `toHex`, `toStringRadix`, `toIntExact`, `toFloat`; `+ - * / %` (rounding toward zero, as `Int`'s), `divMod`, `floorDiv`, `floorMod`, `negate`, `abs`, `signum`, `pow`, `gcd`, `lcm`, `sqrt`; `==`, `<`, `compare`, `hash`, `Std.Num.Bits`'s operations in two's complement, and `Integer`, so a literal is one where a `BigInt` is wanted |
| `Std.Sigma` | `Sigma a b`, a dependent pair: an `x : a` and a `b x` (made by `Sigma`); `first`, `second` |
| `Std.Collections.List` | `map`, `foldr`, `foldl`, `forEach`, `filter`, `filterMap`, `reverse`, `append`, `zip`, `take`, `drop`, `range`, `sortBy`, `lookup`, `nth`, ... |
| `Std.Collections.Vec` | `Vec n a`, a list of length `n` (`Nil`, `Cons`, and `#[..]` literals): `head`, `tail`, `index`, `map`, `foldl`, `forEach`, `append`, `zip`, `splitAt`, `fromList`, ... |
| `Std.Collections.Sequence` | `Sequence`, the trait of what a `#[..]` literal can build besides a list |
| `Std.Collections.Array` | [arrays](#arrays): `Array`, the runtime's operations on it (`length`, `push`, `slice`, ...), and the rest, none of it able to fail but `getOrAbort`, `replace` and `withoutLast`: `get`, `set`, `map`, `foldl`, `forEach`, `filter`, `range`, `zip`, ..., and `checkIndex`, `at`, `indices`, for indices of type `Index (length xs)`, each with its proof |
| `Std.Collections.Vector` | `Vector a`, a persistent RRB vector: `get`, `set`, `pushBack`, `pushFront`, `popBack`, `popFront`, `append`, `splitAt`, `map`, `filter`, folds, `forEach`, ...; and `#[..]` literals, through its `Sequence` instance |
| `Std.Collections.Map` | `Map k v`, keys in order by an `Ord k` its type keeps (`MapBy k o v`): `insert`, `lookup`, `member`, `getOr`, `delete`, `adjust`, `insertWith`, `map`, `foldr`, `forEach`, `keys`, `values`, `minEntry`, `toList`, `fromList`, ... |
| `Std.Collections.HashMap` | `HashMap k v`, a hash array mapped trie, keyed by a `Hash k` its type keeps (`HashMapBy k h v`): `insert`, `lookup`, `member`, `getOr`, `delete`, `adjust`, `insertWith`, `alter`, `foldl`, `forEach`, `map`, `filter`, `union`, `keys`, `values`, `toList`, `fromList`, ... |
| `Std.Collections.Set` | `Set a`, the same for sets (`SetBy a o`): `insert`, `member`, `delete`, `union`, `diff`, `intersect`, `subset`, `minElem`, `forEach`, `toList`, `fromList`, ... |
| `Std.Collections.Tree` | `Tree a`, an unbalanced search tree, by `<`: `insert`, `member`, `delete`, `minElem`, `maxElem`, `size`, `depth`, `toList`, `toVec`, `fromList`, `foldr`, `forEach`, `map`, `toStream`; compared by its elements in order, not its shape |
| `Std.Sort` | a stable merge sort, used through the module (`use Std.Sort as Sort`): `Sort.by`, `Sort.byKey` (by a key), `Sort.arrayBy`, `Sort.vectorBy`; of integers `sort`, `Sort.descending`, `Sort.array`, `Sort.vector`; `isSorted`, `isSortedBy` |
| `Std.Collections.UnionFind` | `UnionFind a`, disjoint sets of `0` to `size - 1`, persistent, each group holding an `a`: `make`, `add`, `find`, `same`, `union`, `unionWith`, `count`, `sizeOf`, `value`, `setValue`, `groups` |
| `Std.Collections.Graph` | `Graph a`, a directed graph of the vertices `0` to `size - 1`, persistent, each holding an `a`: `make`, `add`, `addEdge`, `removeEdge`, `fromEdges`, `fromKeyed` (from things with names), `fromList`, `successors`, `hasEdge`, `edges`, `map`, `transpose`, `induced`; `stronglyConnected`, each component after those it leads to, and `condense`; `topSort`, or the cycle that forbids it; `reachable`, `postorder`, `path`, `distances`, `components`; each answer in an order it promises |
| `Std.Collections.Mut.Array` | `Array a` (`MArray a` in a type error), an array used linearly and so changed in place, its length fixed: `new`, `tryRead`, `readOr`, `read` (which aborts outside it), `write`, `modify`, `swap`, `generate`, `freeze`, `thaw` |
| `Std.Collections.Mut.Vector` | `Vector a`, contiguous and growing by doubling, as Rust's `Vec`; linear, as all of `Std.Collections.Mut` is: `new`, `withCapacity`, `reserve`, `capacity`, `replicate`, `pushBack`, `popBack`, `truncate`, `clear`, `len`, `get`, `getOr`, `last`, `set`, `updateAt`, `swap`, `foldl`, `fromArray`, `fromList`, `fromVec`, `toVec`, `freeze`, `done` |
| `Std.Collections.Mut.HashMap` | `HashMap k v`, a hash table written in place, linear as `St` is (each operation takes the table and gives it back, a read beside what it read, boxed): `new`, `withCapacity`, `insert`, `insertWith`, `lookup`, `member`, `getOr`, `adjust`, `delete`, `clear`, `size`, `foldl`, `entries`, `keys`, `values`, `fromVec`, `done` |
| `Std.Collections.Mut.UnionFind` | `UnionFind a`, disjoint sets whose `find` compresses the path it takes: the persistent one's `make`, `add`, `find`, `same`, `union`, `unionWith`, `count`, `sizeOf`, `value`, `setValue` and `groups`, each giving the union-find back; and `new`, `done` |
| `Std.String` | by bytes: `byteLength`, `slice`, `take`, `drop`, `byteAt`, `byteOrStop`, `indexOf`, `search`, `contains`, `startsWith`, `split`, `lines`, `words`, `trim`, `toUpper`, `toInt`, `equal`, `compare`, `compareBytes`, `lessThan`, ...; by characters: `chars`, `fromChars`, `toCharArray`, `fromCharArray`, `charAt`, `charLength`; and `join`, `concatAll`, `unlines`, `unwords`, `repeat`, `fromList` |
| `Std.Bytes` | byte arrays, `Array UInt8`, used through the module (`use Std.Bytes as Bytes`): `Bytes.fromString`, `Bytes.toString`, `Bytes.toHex`, `Bytes.fromHex`, `Bytes.empty`, `Bytes.length`, `Bytes.get`, `Bytes.getOr`, `Bytes.set`, `Bytes.push`, `Bytes.slice`, `Bytes.append`, and the wider unsigned integers by their bytes, `Bytes.getU16LE` ... `Bytes.setU64BE` |
| `Std.Json` | JSON: `Json` (`Null`, `Json.Bool`, `Json.Int`, `Json.Float`, `Json.String`, `Array`, `Object`), `parse` (`Err` the offset and what went wrong), `parseSpanned`, `render`, `renderIndented`, `quote`; `get`, `index`, `path`, `asInt`, `asString`, ... |
| `Std.String.Parse` | parser combinators, after megaparsec: `Parser s a` over a `Stream` (a `String`, a `Vector`), `run`, `parse` (an error's span and text), `pure`, `map`, `bind`, `alt`, `try`, `label`, `many`, `some`, `sepBy`, `between`, `chainLeft`, `satisfy`, `single`, `chunk`, `takeWhile`, `eof`, ...; and errors that say what was found and wanted |
| `Std.String.Parse.Char`, `Std.String.Parse.Lexer` | characters, strings and white space (`char`, `string`, `space`, `digit`, `eol`, ...); lexemes (`space` with comments, `lexeme`, `symbol`, `decimal`, `hexadecimal`, `float`, `signed`, `charLiteral`) and indentation (`indentGuard`, `indentBlock`, `lineFold`) |
| `Std.Char` | `code`, `fromCode`, `fromCodeSafe`, `isDigit`, `isAlpha`, `isSpace`, `isUpper`, `toUpper`, `toLower`, `digitToInt`, `hexDigitToInt`, `equal`, `compare`, `lessThan`, ... (the classes ASCII only) |
| `Std.Console` | `print`, `println`, `eprintln` (as `display` writes a value), `prompt`, `readLineOr`, `readWord`, `promptUntil`, `readAll`, `readLines`, `readText`, `printLines`; and `withInput` (the lines read given) and `withOutput` (what is written kept), each passing the rest of the console on, so a program that talks to a person runs with no one there; `withStdin` (the bytes `readExact` reads given) |
| `Std.Eff` | `Eff` and `Runtime`, the effects the runtime does itself, named together |
| `Std.Fs`, `Std.Process` | `readToStringOr`, `tryReadDir`, `writeLines`, `existsAll`; `argCount`, `arg`, `envOr`, `exitFailure`, ...; `run "git" #["status"]`, another program run to its end, its `Output`'s `status`, `stdout` and `stderr` kept, `runOk`, `runInherit`, and a `Command` built with `command`, `withArgs`, `withDir` and `withEnv` and run with `runCommand` |
| `Std.Terminal` | the terminal a key at a time: `Event` (`Pressed`, `Pasted`, `Resized`, `Closed`), `Key` (`code`, `ctrl`, `alt`, `shift`; `keyCode`, ... from other modules), `Code`; `nextEvent`, `nextKey`, `withRawMode`, `enterRaw`, `leaveRaw`, `size`, `key`, `ctrl`, `alt`; and `withEvents` (the events read given, with no terminal) |
| `Std.Net`, `Std.Tls` | TCP: `Listener`, `Stream`, `listen`, `accept`, `connect`, `read`, `readText`, `write`, `writeText`, `close`, `closeListener`, `setTimeout`, `port`, `lookup`; and a stream made a TLS session, `Tls.connect`, `Tls.connectTrusting`, `Tls.accept` (rustls, from PEM files) |
| `Std.Http` | HTTP/1.1, over `Std.Net` and `Std.Tls`: `Request` (`method`, `path`, `query`, `headers`, `body`), `Response` (`status`, `headers`, `body`), `text`, `html`, `json`, `response`, `withHeader`, `header`, `bodyText`, `requestText`, `reason`; a server, each connection on a thread of its own, `serve`, `serveWith`, `serveOn`, `serveOne`, `serveTls`, within `Limits` (`defaultLimits`), refusing what is not plainly one request; and a client, `get`, `post`, `request`, `requestWith` (`defaultClientLimits`), `parseUrl` |
| `Std.Path` | paths as strings, never touching the disk: `join`, `joinAll`, `parent`, `fileName`, `fileStem`, `extension`, `withExtension`, `withFileName`, `components`, `isAbsolute`, `normalize` (`/` and `\` both taken, `/` written) |
| `Std.Log` | the effect `Log`: `Level` (`Level.Debug`, `Level.Info`, `Level.Warn`, `Level.Error`), `log`, `debug`, `info`, `warn`, `error`; and handlers, `captured` (each line, with its level), `silenced`, `atLeast` |
| `Std.Exn` | an effect: `throw` (which fits where any type is wanted), and `toResult`, `catch`, `withDefault`, `toMaybe`, `ofResult`, `ensure`; for a failure nothing recovers from, the effect `Abort` and its `abort` |
| `Std.Ref` | shared mutable cells: `Ref`, `new`, `get`, `set` (the effect `Mut`), and over them `modify`, `swap`, `getAndModify`, `modifyAndGet`, `bump`, `repeatN` |
| `Std.St` | state threaded through, a value rather than an effect: a cell, `StRef a` (`newRef`, `getRef`, `setRef`, `modifyRef`, `value`), whose changes give a new one, and an array, `StArray a`, linear and so written in place (`newArray`, `get` (which aborts outside it), `getOr`, `tryGet`, `set`, `length`, `modify`, `swap`, `freeze`, `thaw`, `fromVec`, `toVec`), each operation giving it back; `forRange` and `while` thread it through a loop |
| `Std.Compact` | compact regions: `Compact a`, a value copied into memory the collector treats as one object, for data built once and read for long: `make`, `get`, `add` (into the same region, sharing what is there), `size`; and `==` and `hash` by what it holds. What could hold a `Ref`, a mutable array, a thread, a channel, a `TVar` or a function is refused where its type is known, and at run time otherwise |
| `Std.Thread` | the runtimes' green threads: `spawn`, `await`, `cancel`, `both`, `awaitAll`, `parMap`, `race`, `timeout`; channels, `newChannel`, `send`, `receive`; `bracket`, `finally`, `defer`; and guests that use this thread's handlers, `spawnHosted`, `remote` (see [Threads](#threads)) |
| `Std.Stm` | transactions: `TVar a`, `new`, `read`, `write`, `modify` (and `newNow`, `readNow` outside a transaction), run by `atomically`; `retry`, `check`, `orElse` |
| `Std.State` | an effect: `get`, `put`, `modify`, `getWith`, `swap`, and `run`, `eval`, `final` from a first state |
| `Std.Yield` | an effect: `yield`, `each`, and `collect` into a list |
| `Std.Low` | C's memory as an effect, the first step of the low-level fragment (`docs/LOW.md`): `Buffer a len`, a pointer whose length (a `UInt32`) is in its type; `Mem`, with `pushFrame`, `popFrame`, `alloca`, `malloc`, `free` (its handle taken once, `[1]`), `index`, `update`, `length`, `toList`, `withFrame`; and `runMem`, `runMemFrom`, which run it on a model of the heap that stops at a use after free, a use after a frame, or an index out of bounds with a `Fault` (`describe` says it), and `live`, `contents`, `disjoint`, `leaked` to look into what is left |
| `Std.Low.Host` | `CBuffer a`, a buffer in C's own memory, to hand to the C made from `Std.Low` functions: `new`, `fromList`, `toList`, `write`, `release` |
| `Std.Ffi` | calling C (see [Calling C, and being called](#calling-c-and-being-called)): `open`, `function`, `Arg`, `callInt`, `callFloat`, `callString`, `callUnit`, ..., and C's memory by `Ptr`: `alloc`, `free`, `readInts`, `writeInts`, `sizeOf`, ... |
| `Std.Stream` | consumers and transformers of what is yielded: `toVec`, `toList`, `forEach`, `fold`, `sum`, `count`, `take`, `takeWhile`, `first`, `any`, `all`, `find`, `map`, `filter`; and producers, `range`, `repeat`, `iterate`, `ofList`, `ofVec` |
| `Std.Random` | SplitMix64: `withSeed` (the same numbers from the same seed), `withSeedFrom`, `between`, `nextFloat`, `bool`, `choose`, `shuffle`, and the pure `step`, `seed`, `stepBetween`, `stepFloat`; and secure randomness, the effect `Entropy`, which no seed touches: `secureToken` (hex), `secureInt`, `secureBetween` |
| `Std.Time` | `withClock`, `withTickingClock`, `timed`, `elapsed`, `time`, `timeRuns`; units (`seconds`, `millisPerDay`, ...); `formatNanos`, `formatMillis`, `formatDuration`; dates in UTC, `utc` (a `DateTime`), `formatTimestamp`, `formatDate`, `formatReadable`, `formatAgo`, `monthName`, `weekdayName` |
| `Std.Bench` | after Criterion: `bench`, `benchWith`, `benchUnits` (calibrated, warmed up, sampled; the best, the median and the spread), `report`, `runAll`, `formatReport`, `formatCount`, `middle` |
| `Std.Test` | assertions, the `Test` effect: `assert`, `assertEq`, `assertNeq`, `assertTrue`, `assertFalse`, `refute`, `failWith`, and `didFail`, `failure`, `assertFails` to check that something fails |
| `Std.Test.Property` | properties checked on a hundred generated cases, the same every run; a generator is a function performing `Gen` (`pick`, `between`, `bool`, `element`, `oneOf`, `maybe`, `vector`, `char`, `text`); `check`, `forAll`, `replay`, `generated`, `sample`; a failing case shrunk by its draws |
| `Std.Test.Fuzz` | a function run on text made by changing examples (`mutated`, `changed`, `noise`), what fails shrunk to the fewest changes |
| `Std.Macro`, `Std.Elab` | for [macros](#macros) and derives written in Idyll: tokens (`TokenTree`), `quote!`, the effect `Expand`; a declaration as data (`Data`, `Ctor`, `Term`, `Decl`), the effect `Elab` |

A module and its type share a name, so its constructors are
`Std.Num.Nat.Nat.Z`, or bare after `use Std.Num.Nat.Nat.*`. The type itself
is in the prelude, so `Nat`, `Nat.Z` and `Nat.S` need no `use`.

```idris
> use Std.Collections.List (map, sum, reverse, length)
> sum (map (\(x : Int) -> x * 2) (reverse #[1, 2, 3]))
12 : Int
> length #[1, 2, 3]
3 : Int
```

Grades run through it all, [worked out](#worked-out-grades) from each
definition: a function takes what it uses once at `1`, what it may drop or
only looks at with `[0..1]`, and what it uses many times with `[]`.
`length` drops the elements, so takes the list with `[0..1]`; `sum` adds
each, so takes it with `1`; `append` takes both its lists with `1`. A
function you hand it fits wherever its grades are within those asked for:
`map` calls its function for each element, so takes it with `[]`, and the
function it is given may use its argument any number of times, so the list
is taken with `[]` too. A fold hands what its function made back to that
function, so takes it, the start and the list with `[]`; [Working out
grades](#working-out-grades) shows why.

Where a type can say more, it does. A vector's length is in its type, so
indexing it with a `Fin` of that length cannot fail, and two vectors
zipped must be as long as each other:

```idris
> use Std.Collections.Vec (Vec, zip, fromList, index)
use Std.Collections.Vec.Vec.*
use Std.Num.Fin.Fin.*
> index (FS FZ) (fromList #[10, 20, 30])
20 : Int
> zip (Cons 1 Nil) (Cons 2 (Cons 3 Nil))
Error: type mismatch
   │ ╰── expected Vec (S Z) ?0, but this has type Vec (S (S Z)) Int
Error: unsolved metavariable
```

(`fromList` takes a list to a vector of the list's length, which its type
computes: `Vec (Std.Collections.List.size xs) a`.) An array's length isn't
in its type, but an index can be checked once and then carry the proof
(see [Arrays](#arrays)): `checkIndex xs i` gives an `Index (length xs)`,
which `at` takes and cannot fail with.

```idris
> use Std.Collections.Array (checkIndex, at)
> xs : Array Int
xs = #[10; 20; 30]

xs : Array Int
> case checkIndex xs 2 of
  Just i -> at xs i
  Nothing -> 0

30 : Int
```

The proofs about `Nat` are functions to an equality, and a decision says
why, either way:

```idris
> use Std.Num.Nat (Nat, plus, plusComm, decEq, fromInt)
use Std.Num.Nat.Nat.*
use Std.Eq (Eq)
use Std.Dec (isYes)
> plusComm
: (n : [1] Nat) -> (m : Nat) -> Eq Nat (plus n m) (plus m n)
> three : Eq (plus (S Z) (S (S Z))) (plus (S (S Z)) (S Z))
three = plusComm (S Z) (S (S Z))

three : Eq Nat (S (S (S Z))) (S (S (S Z)))
> isYes (decEq (fromInt 3) (fromInt 3))
True : Bool
```

(An equality's type is shown with the type it is an equality in, `Eq Nat
x y`, which is how it is applied underneath; it is written `Eq x y`.)

The collections that share their parts — arrays and vectors — take them
with `[]`, and so does what they hand a function: an element, or a fold's
accumulator. A vector is built by folding `pushBack` over a range, and
grows a tree of 32-element chunks underneath:

```idris
> use Std.Collections.Vector (Vector, pushBack, empty, range, foldl, get, len)
> grow : Vector Int -> Int -> Vector Int
grow v x = pushBack v (x * x)

grow : Vector Int -> Int -> Vector Int
> get (foldl grow empty (range 0 100)) 99
Just 9801 : Maybe Int
```

Exceptions, state and generators are effects with handlers, as in
[Effects](#effects), and the handlers are ordinary functions:

```idris
> use Std.Exn (Exn, throw, toResult)
> safeDiv : Int -> Int -> Int ! Exn String
safeDiv a b = if b == 0 then throw "divide by zero" else a / b

safeDiv : (_ : [0..1] Int) -> Int -> Int ! Exn String
> toResult (\(u : ()) -> safeDiv 7 0)
Err "divide by zero" : Result String Int
```

`:find` and the `Ctrl-F` finder search the standard library too (see
[Finding things](#finding-things-and-proving-them)), and `:prove` uses
what it has.

## Boxes

A grade on a parameter says how a *function* uses its argument. To put a
grade on a *value* — to hand someone "an `Int` you may use three times" —
wrap it in a box. `a [r]` is the type of an `a` that can be used `r`
times. This is Granule's graded modality, written after the type as
Granule writes it; `a []` means `a [0..∞]`.

```idris
> Int [3]
: Type
> (Int -> Int) [0..1]
: Type
```

### A grade before the type, a box after it

Brackets mean three things in Idyll, told apart by where they stand:

| Written | Where | What it is |
| --- | --- | --- |
| `(x : [2] Int)` | before a binder's type | the binder's grade: how often the function uses `x` |
| `Int [2]` | after a type | a box type: an `Int` its opener may use twice |
| `[e]`, `[x]` | around an expression, a pattern | building a box, opening one |

A binder can have both. `copy` below is shown as `(_ : [1] Int [2]) ->
Int`: its parameter is a box of an `Int` good for two uses, and `copy` uses
the box itself once, by opening it. The grade before the type counts uses of
the binder; the one after counts uses of what is in the box:

```idris
> \(x : [1] Int [2]) -> x
: (x : [1] Int [2]) -> Int [2]
> \(x : [2] Int) -> [x]
: (x : [2] Int) -> Int [2]
```

A box type comes after the type because it is part of the type, as `List`
is, and can stand where there is no binder: in a result, or inside another
type. It takes in the whole application before it: `Maybe Int []` is a box
of a whole `Maybe Int`, and `Maybe (Int [])` a `Maybe` of a box.

```idris
> \(m : Maybe Int []) -> let [n] = m in (n, n)
: (m : Maybe Int []) -> (Maybe Int, Maybe Int)
> \(m : Maybe (Int [])) -> m
: (m : Maybe (Int [])) -> Maybe (Int [])
```

Make a box with square brackets — *promotion*. The expected type says what
grade it must provide:

```idris
> [3] : Int [7]
[3] : Int [7]
```

(Brackets after a *function* are still an argument: `f [x]` applies `f` to
the box `[x]`. Only after a type are they a grade.)

Open one with `let [x] = box in body`. Inside, `x` has the box's grade:

```idris
> \(b : Int [2]) -> let [x] = b in x + x
: (b : Int [2]) -> Int
> \(b : Int [2]) -> let [x] = b in x
Error: usage mismatch
   │ ╰── x has grade 2, but is used once
```

The box *itself* is an ordinary value: `b` is used once, by being
opened. A parameter can be opened on the spot with the pattern `[x]`, in a
lambda or an equation. So a function that ignores its argument, or
duplicates it, can be written honestly by asking for a box:

```idris
> drop : {a : Type} -> a [0] -> ()
drop [x] = ()

drop : {a : Type} -> (_ : [1] a [0]) -> ()
> copy : Int [2] -> Int
copy [x] = x + x

copy : (_ : [1] Int [2]) -> Int
> (\[d] x -> x) : {t : Type} -> t [0..1] -> t -> t
: {t : Type} -> t [0..1] -> t -> t
```

`a []` is a value you may use as often as you like (the `!a` of linear
logic):

```idris
> \(b : Int []) -> let [x] = b in x + x + x
: (b : Int []) -> Int
```

### Boxing multiplies

To build something usable `r` times, you need everything inside it `r`
times over. Here the result must be usable 3 times, and it mentions `x`
once and `y` twice — so it needs `x` 3 times and `y` 6 times:

```idris
> foo : Int [3] -> Int [6] -> Int [3]
foo [x] [y] = [x + y + y]

foo : (_ : [1] Int [3]) -> Int [6] -> Int [3]
```

Give it an `Int [5]` for `y` instead and the arithmetic no longer works
out:

```idris
> foo : Int [3] -> Int [5] -> Int [3]
foo [x] [y] = [x + y + y]

Error: usage mismatch
   │ ╰── y has grade 5, but is used 6 times
```

With no expected type, a box's grade is worked out from how it is used —
and if it isn't used, there is nothing to go on:

```idris
> let [x] = [3] in x + x
6 : Int
> [3]
Error: unsolved metavariable
   │ ╰── could not infer the grade of this box
```

Grades are part of a box's type, and there is no conversion between them:
an `Int [1]` is not accepted where an `Int [0..1]` is wanted. Open the box
and make a new one.

### Why a value needs a box

A grade on a binder describes that binder, and some values have none: a
function's result, a constructor's field, a list's element. A field is
linear, `[1]`, in every module, so that a pair or a `Maybe` can hold
anything, a mutable array too, and what comes out of a value has its grade.
So both halves of a linear pair are used once at most:

```idris
> \(p : [1] (Int, Int)) -> case p of (a, b) -> a + a + b
Error: usage mismatch
   │ ╰── a has grade 1, but is used 2 times
```

A box in the field carries its own grade out with it:

```idris
> \(p : [1] (Int [], Int)) -> case p of (box, b) -> let [a] = box in a + a + b
: (p : [1] (Int [], Int)) -> Int
```

Where there *is* a binder, its grade is usually the simpler way to say the
same thing. `withDefault` uses `d` on one of its two equations, so `d`'s
grade is worked out as `0..1` (see [Worked-out grades](#worked-out-grades)),
and a caller passes a plain value; `fromMaybe` asks for a box, and its
callers write the brackets:

```idris
> data Maybe a = Nothing | Just a
use Maybe.*

Maybe : (a : Type) -> Type
Maybe.Nothing : {a : Type} -> Maybe a
Maybe.Just : {a : Type} -> (_ : [1] a) -> Maybe a
> withDefault : {a : Type} -> a -> Maybe a -> a
withDefault d Nothing = d
withDefault d (Just x) = x

withDefault : {a : Type} -> (_ : [0..1] a) -> (_ : [1] Maybe a) -> a
> fromMaybe : Int [0..1] -> Maybe Int -> Int
fromMaybe [d] m = case m of
  Nothing -> d
  Just x -> x

fromMaybe : (_ : [1] Int [0..1]) -> Maybe Int -> Int
> (withDefault 0 Nothing, fromMaybe [0] Nothing)
(0, 0) : (Int, Int)
> fromMaybe 0 Nothing
Error: type mismatch
   │ ╰── expected Int [0..1], but this has type Int
```

Nothing is boxed for you, since `Int [0..1]` and `Int` are different types:
the brackets at the call say that it hands over something to be used up to
once, and let the checker charge what is in it.

### Where a box can be opened

A box pattern stands in a `let`, a lambda, or in place of a parameter of a
definition of one equation of variables, as `fromMaybe [d] m` is. It may not
stand among patterns being matched yet, so `fromMaybe` opens its box first
and matches with `case`:

```idris
> data Maybe a = Nothing | Just a
use Maybe.*

Maybe : (a : Type) -> Type
Maybe.Nothing : {a : Type} -> Maybe a
Maybe.Just : {a : Type} -> (_ : [1] a) -> Maybe a
> pick : Int [0..1] -> Maybe Int -> Int
pick [d] Nothing = d
pick [d] (Just x) = x

Error: this pattern is only allowed in a single equation of variables
   │ ╰── annotations, grades and unboxing are not supported in a definition by matching yet
Error: this pattern is only allowed in a single equation of variables
Error: type mismatch
pick : (_ : [0..1] Int [0..1]) -> (_ : [1] Maybe Int) -> Int
```

### Reading what is linear

A read from a mutable array gives the array back beside what it read, in a
pair. The pair holds a linear array, so it is linear itself, and what comes
out of it would be used once. So the element comes boxed, `a []`, and may be
used freely once it is opened. That is sound because the array was given it
at `[]`: `write` takes `(x : [] a)`, and a box never lets anything be used
more often than it was given.

```idris
> use Std.Collections.Mut.Array (MArray, new, write, freeze, readOr)
> case readOr 0 (write (new 3 0) 1 7) 1 of (b, m) -> let [x] = b in (x + x, freeze m)
(14, #[0; 7; 0]) : (Int, Array Int)
```

This is why `Std.Collections.Mut`'s reads answer `(a [], ..)`, and its
vector's `get` answers `(Maybe a [], Vector a)`: a box of the whole `Maybe`.

### Boxes and Linear Haskell

Linear Haskell's arrow is linear or not, `a %1 -> b` or `a -> b`, and
`Ur a` is a value that may be used freely even where it is met in linear
code. `a []` is Idyll's `Ur a`: `[e]` builds one where Haskell writes `Ur e`,
and `[x]` opens one where Haskell matches `Ur x`. Idyll's boxes take any
grade, `Int [2]` or `Int [0..1]`, as Granule's do, and so do its binders.

```idris
> ur : {a : Type} -> (x : [] a) -> a []
ur x = [x]

ur : {a : Type} -> (x : a) -> a []
> unur : {a : Type} -> a [] -> a
unur [x] = x

unur : {a : Type} -> (_ : [1] a []) -> a
> unur (ur 5)
5 : Int
```

## Grade polymorphism

Grades are ordinary terms, of type `Grade`: `2`, `0..1`, `∞`, and `+` and
`*` on them. (Numerals and operators only mean grades where a grade is
expected; `1 + 1` is otherwise an `Int`.)

```idris
> let two : Grade = 1 + 1 in \(x : [two] Int) -> x + x
: (x : [2] Int) -> Int
```

So a function can take one as an argument, and be generic in how often
something is used. `app` works for a function of any grade `r`, as long
as it is handed a box good for `r` uses. (A box is handed on here to a
function that takes it once, which is what a [linear
module](#linear-modules) says when nothing else is said: these sessions
start with `@linear`.)

```idris
> @linear
app : {a b : Type} -> {r : Grade} -> (a [r] -> b) -> a [r] -> b
app f [x] = f [x]

app : {a : Type} -> {b : Type} -> {r : Grade} -> (a [r] -> b) -> a [r] -> b
> copy : Int [2] -> Int
copy [x] = x + x

copy : Int [2] -> Int
> app copy [4]
8 : Int
> \(y : [1] Int) -> app copy [y]
Error: usage mismatch
   │ ╰── y has grade 1, but is used 2 times
```

Read `app`'s type from the inside out. `a [r]` is a box good for `r` uses.
`a [r] -> b`, in this linear module, is `(x : [1] a [r]) -> b`: a function
handed such a box, which it uses once, by opening it. And `app` is handed
one of those and a box to match. `app f [x] = f [x]` opens its box, so `x`
has grade `r`, and builds a new one for `f`; building an `r` box out of `x`
uses `x` `r` times (boxing multiplies), which is exactly what `x` has.

Usage is counted symbolically. Calling `f` twice on `[x]` uses `x` `2 * r`
times, and `r + r` is the same grade:

```idris
> @linear
twice : {r : Grade} -> (Int [r] -> Int) [2] -> Int [r + r] -> Int
twice [f] [x] = f [x] + f [x]

twice : {r : Grade} -> (Int [r] -> Int) [2] -> Int [2 * r] -> Int
> once : {r : Grade} -> (Int [r] -> Int) [2] -> Int [r] -> Int
once [f] [x] = f [x] + f [x]

Error: usage mismatch
   │ ╰── x has grade r, but is used 2 * r times
```

Grade expressions are compared up to the laws of arithmetic (`r + r` is
`2 * r`, `r * s` is `s * r`), and a usage fits a grade term by term: `r`
fits `r + (0..1)`. There is no cleverer reasoning than that — Granule hands
such questions to an SMT solver; Idyll doesn't.

## Working out grades

A parameter that says no grade gets `1`, `0..1` or `[]` (see [Worked-out
grades](#worked-out-grades)), and a function given to another takes its
argument at `[]` unless its type says otherwise. Any other grade, one that
depends on a grade variable above all, is yours to write, and Idyll checks
it. A first-order function's can be read off by counting, but a higher-order
or recursive one takes a little algebra: some grades are *given* — what the
functions it is handed do with their arguments — and the rest follow from
them. Five rules are enough, and they are the ones the checker counts by:

1. A variable written once is used once, and uses add up.
2. An argument handed to a parameter of grade `s` is used `s` times over:
   everything in it is used `s` times as often.
3. Only one alternative of an `if`, a `case`, or a set of equations or
   guards runs,
   so a variable is used *either* way: the range that covers each.
4. A field has the grade of the value it came out of.
5. A recursive call is a call like any other: it uses what it is given at
   the grades of its own signature — the grades being worked out.

The answer is then the smallest grade that allows every use, which you
find by writing down what each use demands of it and solving.

### `map`

```idris
map f Nil = Nil
map f (x :: xs) = f x :: map f xs
```

What `f` does with its argument is up to `f`: call it `r`. That is the
given. Call the list's grade, which is wanted, `g`. Then `x` is handed to
`f`, so used `r` times (rule 2), and `xs` is handed to `map`, so used `g`
times (rule 5). Both are fields of the list (rule 4), so both have its
grade `g`: it must allow `r`, and `g`, and `g = r` is the smallest that
does. `f` is called once for each element, of a list of any length: `[]`.

```idris
> map : {a b : Type} -> {r : Grade} -> (f : [] ((x : [r] a) -> b)) -> (xs : [r] List a) -> List b
map f Nil = Nil
map f (x :: xs) = f x :: map f xs

map : {a : Type} -> {b : Type} -> {r : Grade} -> (f : (x : [r] a) -> b) -> (xs : [r] List a) -> List b
> map (\x -> x + x) #[1, 2, 3]
#[2, 4, 6] : List Int
```

`r` is settled at each use, by the function passed: a linear one makes
`map` take the list once, and one that says nothing, `[]`.

### Functions of functions

`compose f g x = f (g x)`. Given: `f` uses its argument `s` times and `g`
uses its `r` times. `g x` is handed to `f`, so it is used `s` times (rule
2): `g` is used `s` times, and `x`, which `g` uses `r` times each time, is
used `s * r` times.

```idris
> compose : {a b c : Type} -> {r s : Grade} -> (f : (y : [s] b) -> c) -> (g : [s] ((x : [r] a) -> b)) -> (x : [s * r] a) -> c
compose f g x = f (g x)

compose : {a : Type} -> {b : Type} -> {c : Type} -> {r : Grade} -> {s : Grade} -> (f : [1] (y : [s] b) -> c) -> (g : [s] (x : [r] a) -> b) -> (x : [r * s] a) -> c
```

`twice f x = f (f x)` hands `f x` to `f`: so `f` is used once outside and
`r` times inside, `1 + r` in all, and `x` is used `r * r` times. Guess
`[2]` for `f`, as the text has it twice, and the checker says what it
counted:

```idris
> twice : {a : Type} -> {r : Grade} -> (f : [2] ((x : [r] a) -> a)) -> (x : [r * r] a) -> a
twice f x = f (f x)

Error: usage mismatch
   │ ╰── f has grade 2, but is used 1 + r times
twice : {a : Type} -> {r : Grade} -> (f : [2] (x : [r] a) -> a) -> (x : [r * r] a) -> a
> twice : {a : Type} -> {r : Grade} -> (f : [1 + r] ((x : [r] a) -> a)) -> (x : [r * r] a) -> a
twice f x = f (f x)

twice : {a : Type} -> {r : Grade} -> (f : [1 + r] (x : [r] a) -> a) -> (x : [r * r] a) -> a
```

`Std.Function` has both with no grades written: they take any function,
and use `x` at `[]`.

### `foldr`

```idris
foldr f z Nil = z
foldr f z (x :: xs) = f x (foldr f z xs)
```

Given: `f` uses an element `r` times and the accumulator `s` times,
`(x : [r] a) -> (acc : [s] b) -> b`. Wanted: `z`'s grade, `g`, and the
list's, `h`.

`z` is used once by the first equation. In the second it is handed to
`foldr`, which uses it `g` times (rule 5), inside what `f` takes as its
accumulator, `s` times (rule 2): `s * g` times. One equation runs (rule
3), so `g` must allow both:

```
1 ⊑ g        s * g ⊑ g
```

The smallest `g` that does is written `s*`: `1`, or `s`, or `s * s`, or
any longer chain of `s`es — `z` is used once at the bottom of the fold,
and each level above it multiplies that by `s`. Likewise `x` is used `r`
times, and the rest of the list is handed to `foldr` (`h`) inside the
accumulator (`s`); both are fields (rule 4), so `h` must allow `r` and
`s * h`, and the smallest that does is `r * s*`. `f` is `[]`. So:

```idris
foldr : (f : [] ((x : [r] a) -> (acc : [s] b) -> b)) -> (z : [s*] b) -> (xs : [r * s*] List a) -> b
```

| `s`, the accumulator's | `s*`, the start's |
| ---------------------- | ----------------- |
| `0` | `0..1` |
| `0..1` | `0..1` |
| `1` | `1` |
| `2` | `1..∞` |
| `[]` | `[]` |

Idyll can't write `s*`, so a fold picks an `s`. With `1`, a linear
accumulator, the start is used once and the list `r` times:

```idris
> foldr : {a b : Type} -> {r : Grade} -> (f : [] ((x : [r] a) -> (acc : [1] b) -> b)) -> (z : [1] b) -> (xs : [r] List a) -> b
foldr f z Nil = z
foldr f z (x :: xs) = f x (foldr f z xs)

foldr : {a : Type} -> {b : Type} -> {r : Grade} -> (f : (x : [r] a) -> (acc : [1] b) -> b) -> (z : [1] b) -> (xs : [r] List a) -> b
> foldr (\x acc -> x + acc) 0 #[1, 2, 3]
6 : Int
```

Guess the start's grade to be the accumulator's, and the list's to be the
element's, and the checker counts what two levels of fold need of each:

```idris
> foldr2 : {a b : Type} -> {r : Grade} -> (f : [] ((x : [r] a) -> (acc : [2] b) -> b)) -> (z : [2] b) -> (xs : [r] List a) -> b
foldr2 f z Nil = z
foldr2 f z (x :: xs) = f x (foldr2 f z xs)

Error: usage mismatch
   │ ╰── xs has grade r, but is used 2 * r times
Error: usage mismatch
   │ ╰── z has grade 2, but is used 1..4 times
foldr2 : {a : Type} -> {b : Type} -> {r : Grade} -> (f : (x : [r] a) -> (acc : [2] b) -> b) -> (z : [2] b) -> (xs : [r] List a) -> b
```

`Std.Collections.List.foldr` picks `s = []`, so that any function fits
it, and then everything is `[]`.

### `all`

```idris
all p Nil = True
all p (x :: xs)
  | p x = all p xs
  | otherwise = False
```

Given: `p` uses its argument `r` times. Wanted: the list's grade, `h`.
`x` is handed to `p`, so used `r` times. (What `p x` gives is a `Bool`,
which the guard looks at once.) The rest of the list is handed to `all`
(`h`) under one guard and dropped under the other (`0`): `all` stops at the
first element that fails. So `h` must allow `r`, `h` and `0`, and the
smallest that does is `(0..1) * r`, anything from none up to `r`.

```idris
> all : {a : Type} -> {r : Grade} -> (p : [] ((x : [r] a) -> Bool)) -> (xs : [(0..1) * r] List a) -> Bool
all p Nil = True
all p (x :: xs)
  | p x = all p xs
  | otherwise = False

all : {a : Type} -> {r : Grade} -> (p : (x : [r] a) -> Bool) -> (xs : [(0..1) * r] List a) -> Bool
> all (\x -> 0 < x) #[1, 2, 3]
True : Bool
> allOf : {a : Type} -> {r : Grade} -> (p : [] ((x : [r] a) -> Bool)) -> (xs : [r] List a) -> Bool
allOf p Nil = True
allOf p (x :: xs)
  | p x = allOf p xs
  | otherwise = False

Error: usage mismatch
allOf : {a : Type} -> {r : Grade} -> (p : (x : [r] a) -> Bool) -> (xs : [r] List a) -> Bool
```

### In Granule

These are Granule's grades, and Granule checks the same types, with an
SMT solver where Idyll compares term by term. There `s*` can be said, by
its two laws, as constraints on a grade variable `g`:

```
foldr : forall {a b : Type, r s g : Interval (Ext Nat)}
  . {(1 : Interval (Ext Nat)) <= g, (s * g) <= g, (1 : Interval (Ext Nat)) <= r}
  => (a [r] -> b [s] -> b) [0..∞] -> b [g] -> (List a) [r * g] -> b
```

Granule accepts this at each `s` of the table, with its `s*` for `g`, and
rejects it with anything less; and it takes `all` at `(0..1) * r` and not
at `r`. It also asks for one thing more, the last constraint: matching the
list looks at it, which is a use, so its grade must allow one. Idyll
doesn't ask that yet (see [What's missing](#whats-missing)).

## Grades in types

A dependent function's result type can mention its argument, and *that* is
a use too. So a binder really has two grades, written as a pair as in
[Gerty](https://github.com/granule-project/gerty): `(x : (s, r) a) -> b`
is used `s` times by the function and mentioned `r` times by `b`. The
second one defaults to `0..∞`, which is why you haven't needed it; `[s]`
is short for `(s, 0..∞)`.

```idris
> (a : (0, 2) Type) -> (x : a) -> a
: Type 1
> (a : (0, 1) Type) -> (x : a) -> a
Error: usage mismatch
   │ ╰── a has grade 1 in this type, but the type mentions it 2 times
```

`(n : (1, 0) Int) -> b` says the type does not depend on `n` at all.
Mentions are scaled by what they pass through, exactly as uses are: if `f`
uses its argument twice, then `f n` mentions `n` twice.

```idris
> \(f : (m : [2] Int) -> Type) -> (n : (0, 2) Int) -> f n
: (f : (m : [2] Int) -> Type) -> Type
```

The second grade is checked where a function *type* is written, so it
can't go on the parameter of a lambda whose type is being inferred; give
that function a signature.

## Inference and holes

### Inferring types

You don't always need to write types down. The checker fills in what it
can from how things are used. Here the type of `x` is worked out from the
argument `5`:

```idris
> (\x -> x) 5
5 : Int
```

If nothing pins a type down, you get an error. Unresolved types show up
as `?0`, `?1`, …:

```idris
> \x -> x
Error: unsolved metavariable
 1 │ \x -> x
   │    ╰───── could not infer the type of the binder x
   │ Help: add a type annotation to pin it down

: (x : ?0) -> ?0
```

There is no automatic generalisation: `\x -> x` doesn't become the
polymorphic identity by itself. Give it a signature with an implicit
argument, as in [Dependent types](#implicit-arguments).

### Holes

Write `_` anywhere a term is expected to ask the checker to work it out.
It reports what it found as a warning:

```idris
> let id (a : [0] Type) (x : a) : a = x in id _ 3
Warning: found hole
   │ ╰── _ : Type  =  Int

3 : Int
```

Holes are handy for leaving out type arguments the checker can deduce,
and for asking "what type goes here?" Solutions can be functions:

```idris
> let apply (a : [0] Type) (b : [0] (x : [0] a) -> Type) (f : (x : a) -> b x) (y : a) : b y = f y
    in apply _ _ (\(n : Int) -> n) 3
Warning: found hole
   │ ╰── _ : Type  =  Int
Warning: found hole
   │ ╰── _ : (x : [0] Int) -> Type  =  \n -> Int

3 : Int
```

If nothing determines a hole, it's an error, and you're told the type the
hole needs to have:

```idris
> let n : Int = _ in n
Error: unsolved hole
   │ ╰── _ : Int, and nothing determines it
```

Holes work in types too: `let x : _ = 5 in x` finds `_ = Int`.

### Goals

A hole the checker fills in is one thing; a part of the program you have
not written yet is another. Write `?name` for that: a *goal*, as Idris and
Agda have them. The checker tells you the type wanted there and what is
in scope, each variable with its type and grade, and the rest of the
program still checks, so you can work around it. In the REPL and a
notebook, which keep the definition to be worked on, that is a warning:

```idris
> pick : (b : Bool) -> (x : Int) -> Int
pick b x = if b then x else ?other

Warning: goal ?other
   │ ╰── ?other : Int
pick : (b : Bool) -> (x : Int) -> Int
> pick True 3
3 : Int
```

What a goal will use is not known yet, so no variable is held to its grade
over one. There, an entry that reaches a goal stops, saying `reached the goal
?other` on standard error, with exit status 1.

Anywhere else (`idyll build`, `idyll run`, `idyll test`, in any profile, and
in every package a build depends on) a goal is an error, and nothing is
built until it is filled. A goal that stands for a proof is erased, as every
proof is, so it would never be reached to stop the program, which would run
on a proof of something false.

## How programs run

A program that checks is lowered to **Cut**, Idyll's intermediate
language, and handed as text to one of Idyll's two runtimes, each a
program of its own: **Glade** (`glade`), a bytecode VM with a JIT, which
starts at once and runs the REPL and debug builds, and **Silo** (`silo`),
which compiles to native code through LLVM, for release builds. Both are
written in Rust, in their own repositories
([Glade](https://github.com/idyll-org/Glade),
[Silo](https://github.com/idyll-org/Silo)). What a program does with memory
and with the world is the runtime's. So running a program needs `glade`
installed, and a release build `silo` (`idyllup` installs both beside
`idyll`; `IDYLL_GLADE` and `IDYLL_SILO` name others).

Cut is based on the sequent calculus, as AxCut is (Schuster, Müller,
Ostermann & Brachthäuser, *Compiling Classical Sequent Calculus to Stock
Hardware*, 2025). Evaluation is call-by-value: a function's argument is
computed before the call, and a `let`'s value before its body. Pass
`--cut` to see what your program became, or use `:ir cut` in the REPL.
This is `double n = n * 2`:

```
def idyll:Main/double (n_1: i64; k_2: ptr) ! {} =
  prim mul(n_1, 2; k_2)
```

There are no expressions in Cut, only statements. A function takes its
arguments and a continuation, `k`, where to send its result, and says after
the `!` which effects it may perform. A statement cuts a value against a
continuation (`<v | k>`), calls a definition, or does a primitive.
`μ̃ x. s` is a continuation that names the value it is given `x` and goes on
with `s`. Every value says how it is represented — an `i64`, a `str`, a
`ptr` to something on the heap — and a box, whose grade has done its work by
then, is only a heap object.

A top-level definition with no parameters is a `val`, computed once,
before the program starts; one with parameters is a `def`. A program's
effects are Cut effects: an operation no handler of the program's own
takes is done by the runtime, as the runtime operation it is declared to
be (`Console.writeOutput`, `Process.argv`, ...).

### Erasure

Whatever has grade `0` is not just unused at run time, it is not
*computed*. An argument to a grade-`0` parameter — every implicit type
argument, for one — is never evaluated, and a grade-`0` box is never
filled. That is why such an argument has to be pure (see
[Types are total](#types-are-total)): its effects would never happen.
Nothing erased reaches Cut at all. A function still waits for an erased
argument, though: `\(p : [0] So (y != 0)) -> x / y` divides once it is
given its proof, and not before.

```idris
> (\(n : [0] Int) -> 5) (6 * 7)
5 : Int
```

A constructor may have an erased field too. There is nothing of it to
show, so it is shown as `_`:

```idris
> data Checked : Type where
  Checked : (n : Int) -> (ok : [0] So (intLt 0 n)) -> Checked

Checked : Type
Checked.Checked : (n : [1] Int) -> (ok : [0] So (0 < n)) -> Checked
> Checked.Checked 3 So.Oh
Checked 3 _ : Checked
```

### Compiling to native code

A release build is native code: `idyll run --release` in a package builds
it with Silo and runs the executable, and `idyll build --release` leaves it
under `target/release/native/`. Silo links with `clang`, which has to be on
your `PATH` (or named by `SILO_CLANG`). A lone file has no `target/` to put
an executable in, so make it a package first:

```sh
idyll new Hello
cd Hello                      # and put the program in src/Main.idl
idyll build --release
./target/release/native/Hello
```

A program run for its `main` prints what `main` prints and no answer at
all.

`bench/run.sh` times a few small programs in Idyll against the same in
other languages; [bench/README.md](bench/README.md) has the numbers and
what they do and don't mean, and [docs/BENCHMARKS.md](docs/BENCHMARKS.md)
those of a suite of larger ones.

## Reading error messages

Each message points at the relevant part of your input. Checking
carries on after an error, so one input can report several problems.

| Message | What it means |
| --- | --- |
| `parse error` | the input isn't valid syntax; the message says what was expected |
| `name not in scope: x` | `x` isn't defined here; for a constructor, it says the type it lives under |
| `x is private to M`, `M has no x`, `no module or type P`, `P is a module` | a name from another module that isn't there, or isn't yours to see; see [Modules and packages](#modules-and-packages) |
| ``ambiguous `x` `` | several things are called `x`, and the types don't say which is meant; the candidates are listed. See [One name, several meanings](#one-name-several-meanings) |
| `duplicate binding of x` | `x` is defined (or given a signature) twice in one block; both places are marked |
| `the signature for f has no definition` | `f : t` with no equation for `f`; to annotate an expression, parenthesise it |
| `type mismatch` | a term has a different type from the one needed |
| `this is not a function` | something that isn't a function is being applied to an argument |
| `binder annotation does not match the expected argument type` | a lambda's `(x : t)` disagrees with the type it's being checked against |
| `the recursive binding f needs a type signature` | see [Recursion](#recursion) |
| `unsolved metavariable` | a type, an implicit argument or a box's grade couldn't be inferred; add an annotation |
| `found hole` (warning) | a `_` the checker filled in, and what it filled it with |
| `unsolved hole` | a `_` nothing determines |
| `goal ?x` | the type of a part not written yet, and what is in scope there: an error, but a warning in the REPL and a notebook; see [Goals](#goals) |
| `nothing in scope gives a C t`, `more than one hint gives a C t` | no instance of the trait `C` for `t` (a `+` or `==` on a type without one says this too), or two |
| `cannot tell what to look for` | an instance is wanted before the types say of what; add an annotation |
| `usage mismatch` | a variable is used a different number of times than its grade allows; see [Grades](#grades) |
| `binder grade does not match the expected function type` | a lambda's `(x : [2] t)` disagrees with the grade in the type it's being checked against |
| `a type-level grade needs a function type to check it against` | `\(x : (s, r) t) -> ..` with no signature; see [Grades in types](#grades-in-types) |
| `empty grade range` | `lo..hi` with `lo` greater than `hi` |
| `300 does not fit in a UInt8`, `-1 is negative, and a T cannot be` | a literal outside its type; a grade can't be negative either |
| `this cannot be matched on` | matching on something whose value an earlier pattern already worked out, or whose type isn't data |
| `the patterns do not cover every case` | the missing cases are listed, as patterns |
| `unreachable`, `impossible case` (warnings) | an equation or alternative the ones before it leave nothing for, or that no value can match; write `impossible` for the second |
| `C is not a constructor`, `C is not a constructor of this type`, `C has 2 fields, not 1` | a pattern that can't be right |
| `equations with different numbers of arguments`, `too many patterns` | a definition whose equations disagree, or take more arguments than its type has |
| `cannot tell whether this pattern applies` | matching needs two indices to be equal, and they neither compute to the same thing nor to different constructors |
| `not impossible`, `dot pattern does not match` | an `impossible` or `.e` that matching doesn't bear out |
| `effects not allowed` | something has effects the type it is checked against doesn't allow; with no row, a type allows none |
| `a row has one State at most` | a row with one effect at two different parameters, `{State String, State Int}`; see [Your own effects](#your-own-effects) |
| `f may not terminate` | a recursion the termination checker can't see ending, whose type doesn't say `! Div` |
| `a type must be pure`, `an erased argument must be pure`, `a type cannot depend on this` | something with effects where only total code may go |
| `effects known only inside` | an alternative, a handler's clause or a `let` has an effect told by something bound in it, `Exn t` with the hidden `t` of a constructor it matched; handle it there |
| `unhandled effects` | effects left at the top of the program, where only those in `Eff` are handled |
| `main has the wrong type` | `main` isn't `() -> ()`, or has effects `Eff` doesn't; see [The world and `main`](#the-world-and-main) |
| `a sequence literal needs a sequence type`, `T cannot be built with #[..]` | `#[..]` where the type wanted has no `@seq` and no `Sequence` instance (or, as a pattern, no `@seq`), or an `@seq` that names the wrong constructors |
| `the handler does not handle every operation`, `one handler, one effect`, `f is not an operation`, `op is handled twice` | a handler that can't be right |
| `op is resumed more than once` | a handler's clause uses its `k` twice, for an operation not declared `@many` |
| `not every destructor is defined` | a codata value with no equation for one of its type's destructors |
| `universe too large` | an implicit argument (or hole) filled with a type from a larger universe than it allows |
| `T is not strictly positive` | a data type with a constructor that takes a function from the type itself |
| `field too large for its data type` | a field that is a type, or holds one, in a data type that lives in `Type`; say `data T : Type 1 where` |
| `C does not build a T`, `unsupported implicit argument of C`, `a data type's kind ends in Type`, `T has indices, so its constructors need types` | a `data .. where` declaration that isn't well-formed |
| `this is not a box` | `let [x] = e` or a `[x]` pattern where `e` isn't an `a [r]` |
| `C cannot call this` | an `@export` whose type C has no counterpart for |
| `unterminated string literal`, `unknown escape sequence`, `unexpected character` | problems in the text itself |

When a subterm has an error, its type is shown as `?!` so the rest of the
input can still be checked.

## Syntax reference

| Form | Meaning |
| --- | --- |
| `42`, `0xFF`, `0b1010`, `0o755` | `Int` literals |
| `1.5` | `Float` literal, with digits on both sides of the point |
| `"text"`, `'c'` | `String` and `Char` literals; the escapes are `\n`, `\t`, `\"`, `\\`, `\x41`, `\u{1F600}`, ... |
| `"a ${x} b ${y:?}"` | a string with holes, each `display`ed, or, with `:?`, `debug`ged |
| `True`, `False` | `Bool` literals |
| `()` | the unit value, and its type (also called `Unit`) |
| `Int`, `Float`, `Char`, `String`, `Bool`, `()`, `Grade` | built-in types; and the integers of a width, `Int8` ... `Int32`, `UInt8` ... `UInt64` |
| `Type`, `Type 1`, … | universes: `Type` (`Type 0`) is the type of `Int`, `Type : Type 1`, and so on |
| `x` | a variable |
| `f x` | application |
| `a + b`, `a - b`, `a * b` | arithmetic on numbers, or any type with an instance (`+` and `*` also on grades, where a grade is expected) |
| `a / b`, `a % b` | division and remainder, on integers rounding toward zero |
| `(+)` | an operator on its own, as a function |
| `a < b`, `a <= b`, `a > b`, `a >= b`, `a == b`, `a != b` | comparison, giving a `Bool` |
| `a ++ b` | two strings joined |
| `if c then a else b` | choose on a `Bool` |
| `data T a = C a | D` | a data type and its constructors |
| `data T a : k where C : t` | a data type whose constructors give their types, and so can choose its indices |
| `data Void` | a data type with no constructors |
| `codata S a where D : S a -> t` | a codata type, given by its destructors; the first explicit argument is the value observed, `[0..1]` unless graded |
| `s.D`, `S.D s`, `cocase D -> e; E x -> f` | a destructor applied, as a field or a function; a codata value, an alternative for each destructor |
| `(f x).D = e`, `(f x).D.E y = e`, `v.D = e` | a definition by copatterns: an equation for each destructor, projections nesting |
| `a -> b ! e`, `a -> b ! {Log, Div}`, `{Log \| e}` | a function with the effects in a row; a row with a variable for more |
| `Effect`, `Div` | the type of rows, and the effect of maybe not terminating |
| `x : Int ! Div` | a definition whose computation has effects |
| `effect E (a : Type) where op : a -> b` | an effect and its operations |
| `handle e with return x -> r; op x k -> e` | a handler: what the value becomes, and what each operation does; a parameter may be annotated, `op (x : [1] a) k`, with what its operation gives it |
| `@many op : a -> b` | an operation a handler may resume more than once |
| `effect App = {Log, Ask}`, `effect St s = {State s, Div}` | a name for a row |
| `T.K`, `M.x`, `App.Syntax.Expr.Lit` | a constructor under its type; a name from another module |
| `use M`, `use M as C`, `use M (a, b)`, `use T.*`, `use T (K)` | names from elsewhere; see [`use`](#use) |
| `module M where` | a module inside a file, its declarations under it |
| `@pub`, `@pub(pkg)`, `@pub(super)` | who outside its module may see a declaration |
| `@cfg(condition)` | compiled only where the condition holds; see [Conditional compilation](#conditional-compilation-cfg) |
| `@test`, `@export`, `@export(name)` | before a signature: a test, a function C may call |
| `@extract`, `@extract(name)` | before a signature: a `Std.Low` function `idyllic --extract` writes as C ([docs/LOW.md](docs/LOW.md)) |
| `@linear` | at the top of a file, before a blank line: every parameter in it is used once unless it says otherwise |
| `@allow("rule")` | turns a lint of `idyll lint` off for what is under it |
| `macro m where` and rules, `m!(..)`, `m![..]`, `m!{..}` | a macro and its calls; see [Macros](#macros) |
| `main : () -> () ! Eff` | what a program with no expression of its own runs |
| `includeStr "path"` | a file's text, read while the program is compiled, beside the file that says it; see [Embedding a file](#embedding-a-file-includestr) |
| `Console`, `Fs`, `Process`, `Random`, `Entropy`, `Time`, `Test`, `Abort` | the world's effects, which the runtime handles; see [The world and `main`](#the-world-and-main) |
| `Maybe a`, `Result e a` | `Nothing`, `Just x`; `Err e`, `Ok x` |
| `(a, b)`, `(a, b, c)` | a tuple: the prelude's `Pair a b`, nesting to the right; in a term, a pattern or a type |
| `record P = { x : Int, y : Int }` | a record: a type of one constructor with named fields, each of which may mention those before it |
| `P { x = 1, y = 2 }`, `p.x`, `{ p \| x = 3 }`, `P { x = a }` | a record built, read, updated, and matched |
| `P { x, y }`, `{ p \| x, y = 2 }` | a field alone is `x = x` |
| `trait C (a : Type) where`, `trait D a => C (a : Type) where` | a trait: its methods' signatures, and equations for the defaults |
| `instance C Int where`, `instance C a => C (List a) where` | a trait's methods for a type |
| `instance x : C Int where`, `f @{x}` | an instance with a name, used only where it is given by hand |
| `C a => t`, `{auto d : C a} -> t` | a type that wants an instance, found where it is used |
| `@hint` | before a signature: a definition that search may use as an instance |
| `@derive(Debug, PartialEq)` | before a `data` or a `record`: instances written for it |
| `case e of C x -> a; D -> b` | take a value apart; alternatives in a column, or in braces |
| `case e of p \| g -> a` | an alternative with a guard |
| `f (C x) 0 = e` <br> `f _ n = e` | a definition by equations, tried in order |
| `f x \| g = e \| otherwise = e` | guards |
| `f x = e where y = ..` | definitions an equation's right-hand side sees |
| `\(a, b) -> e`, `let (a, b) = e in ..`, `\P { x } -> e` | a tuple or a record taken apart by a lambda, a `let` or a `where` |
| `-1`, `-1.5`, `f -1` | a negative number: a `-` right before a digit, and not right after an operand; `x-1` subtracts |
| `C p q`, `x :: xs`, `_`, `3`, `x@p`, `.e` | patterns: constructor, list cell, anything, literal, as-pattern, dot pattern |
| `f {p} @{q} x = e`, `\{a} x -> e` | patterns for an implicit argument and an `auto` one |
| `f n with e` and `... \| p = ..` under it | matching on what `e` is: see [Views and `with`](#views-and-with) |
| `@match_pattern f : a` | a definition a pattern may name, unfolded by matching |
| `f p impossible` | an equation for a case that can't happen |
| `(+) : t`, `Z + m = m` | defining an operator |
| `infixl 6 <+>`, `infixr 5 ++`, `infix 4 ==` | how operators group: see [Operators](#operators) |
| `(+ 1)`, `(1 +)` | a section: `\x -> x + 1`, `\x -> 1 + x` |
| ``a `f` b`` | `f a b`: a name in backticks, written as an operator |
| `a and b`, `a or b` | short-circuiting: `if a then b else False`, `if a then True else b` |
| `x \|> f`, `f <\| x` | `f x`, in a pipeline |
| `f >> g`, `g << f` | `\x -> g (f x)`: `f`, then `g` |
| `x :: xs`, `Nil` | lists: `::` is an infix constructor, in expressions and patterns |
| `#[a, b, c]`, `#[]` | a sequence: a `List`, or whatever `@seq` type is wanted, also as a pattern; or a type with a `Sequence` instance, a `Vector` |
| `@seq(nil = Nil, cons = (::))` | before a `data`: the constructors `#[..]` builds it with |
| `#[a; b; c]`, `#[x;]`, `#[;]` | an array (`Array a`) |
| `@native f : t` | something each back end implements, declared with its type: arrays, say. Only for `Std` |
| `@terminating` | before a signature (a local one too) or an instance: the definition ends, though the checker can't see why |
| `\x -> e`, `\_ -> e`, `\() -> e` | lambda; `_` for a parameter it doesn't name, `()` for one of type `()` |
| `\(x : t) -> e` | lambda with a typed parameter |
| `\x (y z : t) -> e` | several parameters |
| `a -> b` | function type |
| `(x : a) -> b` | dependent function type |
| `(x y : a) -> b` | several named arguments |
| `(x : [2] a) -> b` | a function that uses its argument exactly twice |
| `(x : [0] a) -> b`, `(x : [] a) -> b` | …never, …any number of times |
| `(x : [0..1] a) -> b`, `(x : [1..∞] a) -> b` | …at most once, …at least once (`inf` also means `∞`) |
| `(x : (s, r) a) -> b` | …`s` times, and `b` mentions `x` `r` times |
| `{a : Type} -> t`, `{a b : Type} {r : Grade} -> t` | implicit arguments, erased unless graded: `{a : [1] Type}` |
| `f {Int}` | an implicit argument given by hand |
| `\(x : [2] t) -> e` | lambda with a graded parameter |
| `a [r]`, `a []` | an `a` usable `r` times; …any number of times |
| `[e]` | make a box |
| `let [x] = e in body` | open a box; `x` gets the box's grade |
| `\[x] -> e`, `f [x] = e` | open a box parameter on the spot |
| `2`, `0..1`, `∞`, `r + s`, `r * s` | grades |
| `f : t` | signature; lower-case names it doesn't bind are bound for it, implicitly |
| `f x (y : t) [z] = e` | defining equation, with patterns |
| `e : t` | type annotation |
| `_` | hole |
| `?name` | goal: a part to write later |
| `let x = e in body` | local binding |
| `let x : t = e in body` | binding with a signature |
| `let f (x : a) : b = e in body` | function definition |
| `let x = 1; y = 2 in body` | several bindings |
| `let { x = 1; y = 2 } in body` | several bindings, explicit braces |
| `let _ = e in body` | `e` run for what it does, then `body` |
| `-- ...` | comment, to the end of the line |

**Names.** Variables start with a lower-case letter or `_`, followed by
letters, digits, `_` or `'` (so `x'` and `go_2` are fine). A parameter's
name must be lower-case; a definition's may be upper-case, for a type
(`Matrix r c = Vec r (Vec c Int)`).

**Reserved words.** `let`, `in`, `data`, `codata`, `where`, `case`, `cocase`, `if`,
`then`, `else`, `effect`, `with`, `use`, `module`, `and`, `or`,
`inf` and `Type`. `mod` is reserved, though nothing uses it yet.
`of` and `handle` are keywords only where they do a keyword's work, and
names everywhere else (a function `handle`, a field `of`): `of` where it
ends a `case`'s scrutinee, and `handle` where it starts a handler,
`handle e with ..`. In a scrutinee, an `of` that is a name goes first
(`case of x of`), after a `.` (`case r.of of`), or in parentheses; and
`handle x` with no `with` after it is the function `handle` applied to `x`.
A handler written directly inside another's expression goes in
parentheses: `handle (handle e with ..) with ..`.
`type` and `do` are ordinary names: an alias is a definition, and one
effect follows another with `let _ =`.
`record`, `trait`, `instance`, `macro`, `auto`, `as` and `infixl` are names
too, except where a declaration uses them, and `impossible` means something
only where an equation's right-hand side would be. `otherwise` is the
prelude's, a definition that is `True`.

## What's missing

These aren't implemented yet. This section shrinks as they land.

- **Grades that aren't constants** don't help at run time: in a function
  for any grade `r`, an argument to a parameter of grade `r` is computed even
  when the function is used at `r = 0`.
- **Fast big integers.** `Std.Num.BigInt`'s integers are written in Idyll,
  over arrays of limbs, not the runtimes' own, and multiply and divide in
  quadratic time.
- **Arithmetic in types.** No arithmetic laws are applied when comparing
  types that mention `Int`s: `x + 1` and `1 + x` are different there. (Grades
  are another matter, and so is addition on `Std.Num.Nat`'s `Nat`.) A `Nat`
  in a type is exact only below 2^128: any two from there up are taken to be
  equal.
- **More of modules.** A module declared at the REPL's prompt
  (`module M where`) is known only in the entry that declares it. There is no
  registry: a dependency is a directory or a git repository.
- **More of pattern matching.** A definition of several equations can't
  annotate or grade its patterns, or open a box with `[x]` (a single
  equation of variables can). A `case` with no annotation to check it
  against has a result type that doesn't depend on what it matched. An
  operator of your own that starts with a colon can be a constructor, `(:+)`,
  but only `::` can be written in a pattern.
- **More of sequences.** A sequence literal builds a type with `@seq`
  constructors, or one with a `Sequence` instance (Std's `Vector`), but only
  the first can be matched: there are no vector patterns, and no array
  patterns. `#[a, b]` doesn't build an `Array` (an array is `#[a; b]`).
- **Termination on `Int`s.** A recursion on an `Int` is seen to end only
  where a test bounds what it counts by a number or, counting up by 1, by a
  parameter passed on as it is, and the step can't take it past the end of
  `Int`; any other bound (`n / 2`, a length worked
  out) needs `! Div`, or `@terminating` to vouch for it. Only a top-level
  recursive definition computes in types: one defined in a `let` inside a
  function stays put.
- **Long computations in types.** A type that computes is worked out while
  the program is checked, up to a limit no ordinary program comes near: a
  definition whose types ask for `fib 90` is refused, "takes too much
  work". A string longer than 1 MiB is not built in a type either, and is
  equal only to itself there. Neither touches what a program does when it
  runs.
- **More of effects.** Another program run with `Std.Process` is waited for
  to its end: its input can't be written, nor its output read, as it runs.
  Rows are sets, so a handler can't handle one `State Int` and leave another.
  What a `handle`'s body and its `return` clause use is counted as used
  once, even where an operation clause doesn't resume.
- **Other kinds of grade.** Grades count uses. Granule's other semirings
  (security levels, …) and its graded *effects* (`a <IO>`) aren't here.
- **Grade approximation.** Types must match grades exactly: an `a [1]` is
  not accepted where an `a [0..1]` is wanted. Open the box and make a new
  one. (A function's grade may be tighter than the type wanted allows, but
  not looser.)
- **Grade reasoning.** Grade expressions are compared in normal form and
  usages term by term; there is no constraint solver. An equation like
  `r + 1 = 3` isn't solved for `r`, and a box's grade, when it has to be
  inferred, is settled by the first use that pins it down.
- **Ranges between variables.** `lo..hi` is only computed with when both
  ends are known numbers; `0..r` is accepted but opaque.
- **Holes, implicit arguments and usage.** What a `_` or an implicit
  argument ends up being filled with isn't counted towards any variable's
  usage.
- **More of the standard library.** `Std`'s equality is for values in
  `Type` only (two types can't be said equal). Its lists' `map` and folds
  take a function that may use what it is given any number of times, so there
  is no fold of a linear accumulator: that wants the grade `s*` of [Working
  out grades](#working-out-grades), which Idyll can't write.
- **Matching through a grade variable.** Matching a value looks at it,
  which is a use, so a function that matches on an argument of grade `r`
  needs `r` to allow one (Granule says so with a constraint, `1 <= r`).
  Idyll checks this when the grade is a number, as a value of grade `0`
  can't be matched, but not yet when it is a variable: given `r = 0` such
  a function would look at a value that isn't there.
- **Universe polymorphism.** Levels are numbers; there are no level
  variables. So one data type can't serve at every level: `List` lives in
  `Type` and holds only types in `Type`, and a list of types is a data type
  of its own, declared `data Types : Type 1 where`.
