# Running a compiler: sessions, batches and threads

`database!` declares a compiler's queries once. The same declaration can then
be driven four ways, and which one a program picks is the difference between
an editor's compiler and a command line's.

| made with                        | what it is                                              | for                          |
| -------------------------------- | ------------------------------------------------------- | ---------------------------- |
| `newSession ()`                  | incremental: remembers what each answer read            | an editor, a prompt          |
| `batchSession ()`                | a batch: each key worked out once, nothing else kept    | `check`, `run`, a build unit |
| `parallelSession db`             | `db`, with every `…Each` on threads                     | many independent files       |
| `sharedSession db`               | the same, a batch's threads sharing one copy of inputs  | large inputs, see below      |

The names follow the database's: `database! { pub Session … }` writes
`newSession`, `batchSession`, `parallelSession` and `sharedSession`; a database
called `Project` writes `newProject` and so on.

All four are a `SessionDb`, and all four are set and asked with the same
generated functions. Nothing else about the compiler changes with the driver.

```idris
use Lingua (database)

database! {
  pub Session
  | input source (file : Int) : String
  | query parsed (file : Int) : (MiniTree, Vector (Int, String)) = parseMini (querySource file)
  | query typed (file : Int) : Result (Vector Diagnostic) String = …
}

setSessionSource db 1 text                   -- an input, set
sessionTyped db 1                            -- a query, asked
sessionTypedEach db (V.fromList #[1, 2, 3])  -- several, asked at once
```

A key is `Std.Hash.Hash` and an answer `PartialEq` (a query compares an
answer with the one before to cut off early), so the types in a declaration
have those; the key and value types written, `SessionKey` and `SessionValue`,
derive `Debug` and `PartialEq` and hash by their `debug` text.

A function that a query's body calls may ask queries itself. Its signature
says so with `SessionFetch`:

```idris
lengthOf : (file : Int) -> Int ! SessionFetch
lengthOf file = file |> querySource |> S.byteLength
```

## A session

`newSession ()` is the engine described in [DESIGN.md §6](DESIGN.md#6-queries-for-an-editor-and-for-a-build):
each answer is kept with what it read, setting an input starts a revision, and
a query asked again is re-run only if something it read changed. A re-run that
answers what it answered before stops there (early cutoff).

Use it wherever the same database outlives an edit: `lsp!` and `repl!` both
make theirs with `newSession ()`.

## A batch

`batchSession ()` runs the same queries with nothing remembered for a next
edit. A key is worked out the first time it is asked for and its answer kept;
that is all. There are no revisions, nothing is recorded about what a query
read, no answer is compared with a previous one, and nothing is a `TVar`.

In effect it is the passes called one after another, in the order they are
needed. An incremental session costs a tenth to a seventh more than that for
a single run of a small language, which is what a batch saves.

```idris
-- A `run`: one file, read once.
runFile : String -> Bool ! Eff
runFile path =
  let
    db = batchSession ()
  in case load db (V.singleton path) of
    Err why -> let
      u = writeLine why
    in False
    Ok files -> case sessionResult db 1 of
      Ok out -> let
        u = writeLine out
      in True
      Err ds -> let
        u = writeOutput (renderToOutput path (sessionSource db 1) ds)
      in False
```

What stays the same in a batch:

- **The data.** The parser still makes the lossless tree and every pass still
  writes its tables and side tables. A batch changes what is remembered between
  queries, not what a query computes.
- **The interface.** `setSessionSource`, `sessionTyped`, `sessionTypedEach` and
  the rest are the functions a session has.
- **Errors.** An input never set, or queries that read each other in a circle,
  raise `QueryError` (`Unset key`, `Cycle keys`) through `Std.Exn`. A session
  told to stop raises `Interrupted`; a batch never does.

What differs:

- Setting an input **forgets every answer**. A batch is for inputs set once,
  before anything is asked.
- `saveSession` on a batch writes nothing worth reading back: a batch records
  no dependencies, and a `persisted` answer is only reusable with them.

## Threads are opt-in

A compiler is sequential until it says otherwise. `sessionTypedEach db files`,
and `queryTypedEach files` inside a query body, ask for several keys at once.
By default they are worked out one after another.

`parallelSession db` answers the same database with each key of an `…Each`
worked out on a thread of its own. It wraps either kind:

```idris
-- A `check`: a batch, its files typed on threads.
let
  db = parallelSession (batchSession ())
  …
  typed = sessionTypedEach db files
in …
```

`…Each` is the only place threads come from. A compiler that never calls
`parallelSession` or `sharedSession` has no thread in it, which matters on a
runtime where a program that can spawn pays for that everywhere.

This is the opposite default from [`make!`](build.md), which compiles units in
parallel unless told not to. A compiler may be used with no build system around
it; when there is one, units are where the work divides.

What a thread sees depends on the database underneath:

- **In a batch**, each thread works its key out in a batch of its own, with a
  **copy of the inputs**. Only what was asked for comes back. Two threads that
  both need the same intermediate query each compute it.
- **In a session**, threads share the database. Every slot is a `TVar`
  (`Std.Stm`), so two threads asking for one key compute it once and the second
  waits for the first. A wait that would close a loop between threads is a
  `Cycle`, not a deadlock.

Inputs are set between asks, not during one.

## Sharing the inputs instead of copying them

`sharedSession db` is meant to be `parallelSession db` with one difference for
a batch: the threads read the inputs from a single shared region instead of
taking a copy each. Idyll has no compact regions, and what reaches a thread
is always a copy, so in this port `sharedSession db` is `parallelSession db`:
each thread gets a copy of the inputs, which answers the same. It is kept so
that a program written for both stays the same.

Copying is the default anyway, because of where Lingua is meant to run. On
Silo, which counts references, every read of a string or record out of a
shared region writes a count that all the threads share, and they wait on
each other for it. A copy per thread is never very slow.

No input may hold a function, a `Ref` or a mutable array: what goes to a
thread is copied, and a `Ref` that would cross is refused when it runs.

## Stopping work under way

Inputs are set between asks, not during one. A program that asks on one thread
and may need to set an input from another, such as a language server whose
edit arrives while a file is being checked, stops the asking first:

```idris
let
  a = interruptSession db          -- every read of db now answers Interrupted
  b = Thread.await checking        -- the thread ends at the next thing it reads
  c = allowSession db              -- db may be asked again
in setSessionSource db 1 text
```

After `interruptSession db`, a query under way ends where it next reads the
database, its key is given back, and whoever asked is raised
`QueryError.Interrupted`. What had already been worked out stays, so nothing
finished is done again. `allowSession db` lets the database answer again.

Stopping is cooperative: a query that reads nothing for a long time runs that
long before it ends. A batch is not interrupted; `interruptSession` on one
does nothing. `lsp!`'s `threaded` server does exactly the four lines above
([server.md](server.md#on-threads)).

## Letting go of a database

A database is a value, and what it holds goes when nothing refers to it any
more. `closeSession db` says so sooner: it lets go of every input and every
answer at the point a compiler is done with them. The database is then as it
was made, and may be set and asked again.

Call it when a database's answers are large and the program goes on after:
a unit's compiler under `make!`, for instance, once it has its interface.
On Silo it also makes certain of what would otherwise wait on the runtime
noticing that a thread which has ended refers to nothing.

## Choosing

| the program                                   | use                                     |
| --------------------------------------------- | --------------------------------------- |
| a language server, a prompt                   | `newSession ()`                         |
| compiles its inputs once and exits            | `batchSession ()`                       |
| the same, over many files that do not depend on each other | `parallelSession (batchSession ())` |
| a unit's compiler under `make!`               | `batchSession ()`: the build already runs units at once |

A compiler written this way keeps a session for its editor and prompt, makes
`check` a parallel batch, and `run` and its unit compiler plain batches.
[examples/Session](../examples/Session/src/Session.idl) declares a database
and tests setting, asking, changing an input, and saving and loading it.

## What an edit cost

`logSession db` answers the keys worked out since it was last asked, which is
how a test says what an edit cost: set an input, ask, and compare the log with
the keys that should have been worked out again. What a database worked out is
kept between runs with `saveSession` and `loadSession`, which are written when
a query is `persisted`.
