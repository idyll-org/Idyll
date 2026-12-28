# Examples

Each directory here is a package: an `Idyll.toml` and a `src/` whose
`Main.idl` has the `main` that runs. To run one, go into its directory and
run `idyll run`, which runs it on Glade, Idyll's bytecode VM. Add `--release`
for native code, built by Silo. Either needs that runtime (`glade` or `silo`)
installed.

| Package | What it shows |
| --- | --- |
| [`Tour/`](Tour) | A tour of the language: data types, records and matching in a module of their own, generic arithmetic over any integer type, a sieve in a linear mutable array (`Std.St`), vectors and hash maps |
| [`RockPaperScissors/`](RockPaperScissors) | Rock paper scissors: `Console` reads your moves and `Random` picks the machine's, both effects, so `idyll run -- --demo` plays a whole game with the moves given by `withInput` and the machine seeded |
| [`MiniML/`](MiniML) | A toy ML parsed with `Std.String.Parse`, typed by Hindley-Milner (Algorithm J, type variables kept in a `Std.Collections.UnionFind`, levels for generalizing) and run by a tree-walking interpreter that ties `let rec` through a cell; `idyll run` is its REPL, `-- --demo` a session |
| [`Hello/`](Hello) | `main`, the console, command-line arguments (`idyll run -- Ada Grace`), and `Div` |
| [`Euler/`](Euler) | Project Euler's first ten problems, one module each, `P1` to `P10`. Problem 10 sieves in a mutable array |
| [`Effects/`](Effects) | Effects you declare yourself, and their handlers: a log kept, printed or thrown away, and backtracking search with an operation resumed many times (`@many`); also Std's `State`, `Exn` and `Yield` |
| [`Vectors/`](Vectors) | Dependent types: matrices whose dimensions are in their types, an index checked once and then carried as a `Fin`, and a proof by induction |
| [`Linear/`](Linear) | Grades: `[0]`, `[1]`, `[0..1]`, `[2]`, and `@linear` modules: an insertion sort in place on a mutable array, and tickets that have to be redeemed exactly once |
| [`Buffers/`](Buffers) | C's memory as an effect (`Std.Low`, the first step of `docs/LOW.md`): buffers whose lengths are in their types, `malloc`, `free`, `alloca` in a frame, docs/LOW.md's sum held to its specification, all run on a model of the heap that catches a read after a free and an index past the end; indices proved in bounds; and the same functions as C, `idyllic --extract` |
| [`Hughes/`](Hughes) | John Hughes' "Why Functional Programming Matters" in a strict language: Newton's square root, derivatives and integrals made to converge faster, and a game tree searched by minimax and alpha-beta, each an infinite producer glued to a consumer, written with codata; Fibonacci tied in a knot, and a search that stops at the first hit (`Std.Stream`) |
| [`Threads/`](Threads) | Green threads (`Std.Thread`) and transactions (`Std.Stm`): `parMap`, a channel fed by two threads, transfers between accounts that `retry` until there is money, and `orElse`. Glade and Silo only: the reference interpreter runs no threads |

`Euler` sets `backend = "silo"` for its debug profile: its sieve does
millions of writes to an array of two million, so even a plain `idyll run`
builds it into native code.

`idyll-driver/tests/examples.rs` builds every package here and checks what
each prints. The tests that hold `IdyllBoot/` to the Rust compiler
(`compiler/idyllic/tests/boot.rs`) take every `.idl` file here as a program
as well, and run the packages.
