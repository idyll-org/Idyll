# 15. Glade, the bytecode runtime

**Status: draft.** Glade (`glade`, repository idyll-org/Glade) is Idyll's
default runtime: a register bytecode virtual machine with a JIT that compiles
what runs often to machine code (x86-64 and AArch64), a generational
garbage collector, and a scheduler of green threads. The REPL, `idyll run`,
`idyll test` and debug builds run on it. This chapter says what a conforming
Glade must do beyond chapter 14, which every runtime must do. Where this
chapter describes how Glade works rather than what it must do, the paragraph
says **Note.**

## 15.1 Conformance

**Requirement 15.1.1.** Glade is a runtime in the sense of §14.1.1: it must
accept every well-formed program of Cut version 0 (§14.6, §14.18), refuse
every text that is not well formed (§14.6.1) before running any of it, and
run every program it accepts with the observable outcome §14.16 requires,
with each of its engines (§15.4) and at each optimisation level.

**Requirement 15.1.2.** Glade must provide every primitive of §14.9, every
runtime operation of §14.12.1 (including the sockets, the terminal,
`Process.spawn` and `Process.status`, and the calls into C of §14.15.1), the
threads, channels and transactions of §14.14, and libraries of exports
(§14.15.2, §15.7).

## 15.2 What Glade reads

Glade reads one file of Cut text (§14.2, §14.3), version 0. It reads it
with the back end's reader (`cut::parse`, which is the grammar of §14.3), then
removes positions and names (`cut::strip`), so that a program built to be
debugged runs exactly as it would without them (§14.3.9). Glade lowers the
program to AxCut (§17) with the back end's lowering, `cut::lower::executable`
(§17.8.1), which refuses a `μ` where a value is wanted (C-Read-Mu, §14.6.1),
and compiles it to its bytecode.

## 15.3 The command line

```text
glade run   [--backend vm|jit|aot] [-O 0|1|2] [--gc-stats] [--gc generational|copying]
            [--profile-to FILE [--sample-every N] [--sample-hz HZ]]
            [--train --calls FILE | --calls FILE]
            FILE [-- ARGS...]
glade build [--aot] [-O 0|1|2] [--calls FILE] FILE
glade emit  inlined|axcut|bytecode|asm|image [-O 0|1|2] [-o FILE] FILE
glade dap
glade --version
```

### 15.3.1 `glade run`

`glade run FILE -- ARGS` runs the program in `FILE` with `ARGS` as its
arguments (`Process.argv`, §14.13.4): the process is `glade`, not the
program, so its arguments are only what follows `--`. The program runs in the
directory `glade` was started in. Standard input, output and error are the
program's own.

- `--backend` chooses the engine (§15.4): `jit` (the default), `vm`, or
  `aot` (built ahead of time into an executable, which is then run with
  `ARGS`, and whose status is `glade`'s).
- `-O` says how hard machine code is optimised (default 2).
- `--gc-stats` reports, after the run, what the collector did, on standard
  error; `--gc` chooses the collector. Neither changes the outcome.
- `--profile-to` and its options: §15.9. `--train --calls FILE` runs on the
  JIT and writes, to `FILE`, what each call site was seen to enter; `--calls
  FILE` guides an `aot` build by such a file. Neither changes the outcome.
- A program with an export (§14.3.1) is not run: `glade run` builds the
  library of its exports, whatever else was asked, and says where.

**Requirement 15.3.1.1 (status and standard error).** What `glade run`
writes and the status it ends with are, for the four endings of §14.11.1:

| ending | standard output | standard error | status |
| --- | --- | --- | --- |
| returned | what the program wrote, then its answer if `answer str` | what the program wrote | 0 |
| exited with n | what the program wrote | what the program wrote | n (§14.11.3) |
| stopped | what the program wrote | what it wrote, then the stop's message on a line of its own, **without** an `error: ` prefix [D-15.1] [D-15.3] | 1 |
| Glade could not run it (it does not read, is not well formed, its lowering refuses it) | nothing | `error: `, the file's path, and why | 1 |

A run of `glade run` writes nothing of its own to standard output, and writes
nothing of its own to standard error before the program's outcome, except
what `--profile-to` and `--gc-stats` add after it (§15.9). A front end tells a
stop from an exit with status 1 by its own means (§14.13.5).

### 15.3.2 `glade build`

`glade build FILE` builds what `run` would run and stops: the bytecode
image, kept beside the file (§15.7.1). With `--aot`, or for a program with an
export, it builds the executable or library under `target/release/native/`
beside the file, and says on standard error where (`       Built PATH`).
It runs nothing.

### 15.3.3 `glade emit`

`glade emit WHAT FILE` prints what the program is made into, and runs
nothing: `inlined` (the Cut it is lowered from once small definitions are
inlined and calls under a constructor made tail calls), `axcut` (the AxCut),
`bytecode` (the image as text), `asm` (the machine code an `aot` build
compiles to) or `image` (the image itself, written to the file `-o` names).
**Note.** What these print is for a person or a tool to look at, and is not
a contract: it may change between versions of Glade.

### 15.3.4 `glade dap`

Serves one debugging session over the Debug Adapter Protocol (§15.8).

### 15.3.5 Status lines

Glade's own account of what it is doing (`Built`, a build's progress) goes to
standard error, as a verb right-aligned to twelve columns and then what it is
about, in colour only on a terminal and never when `NO_COLOR` is set. A front
end recognises such lines by their shape (§14.13.5).

## 15.4 Engines

Glade lowers Cut to AxCut (§17; Schuster et al., *Compiling Classical
Sequent Calculus to Stock Hardware*, OOPSLA 2025) with the back end's
lowering, `cut::lower::executable` (§17.8.1), which first makes the program
better by the passes of `cut::lower::optimized` (specialising definitions for
the descriptors they are called with, inlining small ones, and tail recursion
modulo context, Leijen and Lorenzen, POPL 2023); compiles AxCut to its
bytecode; and runs the bytecode with one of three engines:

- **`vm`**: the bytecode interpreter alone;
- **`jit`**: the interpreter, compiling to machine code the blocks that run
  often, as they run (the default);
- **`aot`**: the bytecode compiled to machine code ahead of time and linked
  with Glade's runtime library into an executable, with the interpreter
  for what the code generator does not compile.

**Requirement 15.4.1 (the JIT is not observable).** For every program, the
three engines, every optimisation level (`-O 0`, `1`, `2`), the presence or
absence of a training profile, and every setting of the back end's tuning
variables (§15.10) must give the same observable outcome (§14.1.3), up to
the nondeterminism §14.16.2 allows. In particular, when code is compiled, and
whether a value is in a register or in the interpreter's frame, must not be
observable; nor may inlining, specialisation, or the rewriting of tail
recursion modulo context change the order of any effect (they move only
allocations, §14.17).

**Requirement 15.4.2 (AxCut).** Glade must compile, for every program P of
Cut it accepts, the program of AxCut that the lowering of §17.8.1 makes of P
(Requirement 17.2.1), and its bytecode, run by any engine, must have the
outcome the machine of §17.6 gives that program. The lowering must keep
Cut's meaning (Requirement 17.8.2). What Glade adds on top of AxCut is its
own: the bytecode, whose registers are a block's parameters and whose moves
are a `substitute`'s; the JIT and the ahead-of-time compiler, which compile
the bytecode; and a frame stack of heap chunks, on which it keeps the
continuations the lowering says are frames (Requirement 17.8.3). Glade does
not make AxCut linear (§17.7 is Silo's). **Note.** The AxCut `glade emit
axcut` prints is the back end's, unchanged (§17.11).

**Note.** The machine code is generated by Glade itself (`crates/glade/src/codegen`,
x86-64 and AArch64), with no LLVM. On Android the JIT maps executable memory
by `memfd_create` and flushes the instruction cache by hand. iOS allows no
JIT, so Glade does not run on iOS (§16.6 builds libraries for apps there).

### 15.4.1 Effects

**Note.** Glade implements handlers as the back end's lowering chooses
(`docs/CUT.md`, "How the lowering chooses"): an effect with a `@many`
operation, or handled beside one, keeps the continuations between its
`perform` and its handler on the heap as objects, so resuming twice is
invoking an object twice; every other effect is lowered by *evidence passing*
(each function takes the handlers in scope as one hidden argument), a
tail-resumptive clause as a plain call, and any other clause by detaching
the frames above the handler as heap chunks, resumed in place at most once.
A resumption the front end did not prove one-shot is checked at run time
(the `once`/`takeOnce` primitives). Rows (§14.7.1) decide which code may
keep frames; a wrong row is the front end's error.

## 15.5 Memory and threads

**Note.** Values carry their own tags in Glade's registers, so a value taken
at the wrong representation (§14.6.3) goes unnoticed rather than crashing.
Memory is managed by a low-pause generational collector (a copying nursery,
an old generation marked concurrently with a snapshot-at-the-beginning
barrier); `--gc copying` selects a simpler copying collector. A big
integer (§14.9.1) between −2⁶² and 2⁶²−1 is held in its word (a word with its
top bit set, which no address has), not on the heap, and its arithmetic and
comparisons are done in place, in the interpreter and in the machine code
the JIT makes, until an answer outgrows the word.

**Requirement 15.5.1.** Glade's threads are the green threads of §14.14. A
thread has a heap of its own; what crosses between threads is copied, and a
`Ref`, mutable array or continuation that would cross stops the sending
thread with the message `cut_rt::thread::unsendable` gives. **Note.** Glade
runs threads M:N on one worker per core (`IDYLL_THREADS` sets how many),
preempting each after a slice of instructions; a call into the world that
waits (a socket's accept or read) is handed to an I/O thread so the worker
runs other threads meanwhile; a sleep waits on a timer.

**Requirement 15.5.2.** Deep recursion that is not a tail call must not be
limited by the native stack: Glade keeps frames on a stack of heap chunks,
so depth is bounded by memory (§14.11.2).

## 15.6 Libraries of exports

**Requirement 15.6.1.** For a program with exports, `glade run` and `glade
build` build a shared library (named as the system names one, §14.15.3) whose
exported functions have the ABI of §14.15.3 and which defines
`idyll_failed`, `idyll_failure_message` and `idyll_failures_quiet`. A failure
in an exported call ends that call, not the host process.

## 15.7 What Glade keeps on disk

### 15.7.1 The image

**Note.** `glade run` and `glade build` keep the bytecode image of a program
beside its file, as `target/cut/<stem>.<key>.image`, where `<key>` hashes the
program's text, the `glade` executable (its size and modification time) and
the tuning variables that change how Cut is lowered; a later run of the same
text by the same `glade` reads the image back instead of lowering and
compiling again, and older images of the same stem are removed. An image
that does not decode is ignored. A reused image must not change the outcome
(Requirement 15.4.1) [D-15.2].

### 15.7.2 Executables, libraries and the runtime library

An `aot` build writes the executable (or library) under
`target/release/native/` beside the file, named for the file. It links the
compiled image with Glade's runtime library, using the system's C compiler
(`cc`, or Visual Studio's `cl.exe` on Windows; `GLADE_CC` names another). A
release build of `glade` carries its runtime library (`libglade.a`,
`glade.lib` on Windows) and writes it out under `~/.idyll/lib` (or
`$IDYLL_HOME/lib`), in a directory named for the sources it was built from,
pruning other builds' directories unused for a week; a development build
finds the one `cargo build --release -p glade` leaves, or the one
`GLADE_RUNTIME` names. **Requirement 15.7.2.1.** An executable Glade builds
behaves as `glade run` of the same program does, with its own arguments as
`ARGS`, and says a stop the same way (status 1, the message bare on standard
error).

## 15.8 The debugger: `glade dap`

This section is normative for Glade. It is not part of the language: another
runtime need not have a debugger.

`glade dap` serves one session of the Debug Adapter Protocol on standard
input and output. It runs one program of Cut built with positions and names
(§14.3.9; Idyll writes one with `--debug-info`, and `idyll dap` builds one
and hands the session to `glade dap`). It knows nothing of the language the
Cut came from: every name and type it shows is one the Cut gave it.

**Requirement 15.8.1 (launch).** The `launch` request takes:

| field | meaning |
| --- | --- |
| `program` | the absolute path of the file of Cut |
| `args` | the program's arguments (`Process.argv`) |
| `stopOnEntry` | whether to stop before the first statement |
| `entry` | optional: `function`, a definition by the name the program shows it by (`def S @"double"`) or by its symbol; `args`, its arguments written as Cut producers (`21`, `"text"`, `unit`, a constructor applied); `result`, how its answer is represented, as Cut writes a representation, where no call of it in the program says. The session then calls that definition instead of the program's entry, and stops as it is entered. |

The program is lowered without inlining (`cut::lower::debuggable`: copied for
its representations and given its twins, as a debug build is) and compiled
with debug information, and runs on the interpreter alone, one instruction at
a time, with no scheduler.

**Requirement 15.8.2 (requests).** It answers `initialize` (with
`supportsConfigurationDoneRequest`, `supportsFunctionBreakpoints`,
`supportsEvaluateForHovers`, `supportsTerminateRequest`), `launch`,
`setBreakpoints`, `setFunctionBreakpoints`, `setExceptionBreakpoints`,
`configurationDone`, `threads`, `stackTrace`, `scopes`, `variables`,
`evaluate`, `continue`, `next`, `stepIn`, `stepOut`, `pause`, `disconnect`
and `terminate`, with these meanings:

- **Breakpoints** by line stop at the first position (§14.3.9) that starts on
  that line, or the first line after it that has one, and are refused where
  there is none; function breakpoints stop as the definition shown by that
  name is entered.
- **Steps** stop at a *boundary*: the first instruction of a position. Step
  over and step out compare return continuations, not frame counts.
- **The stack** is the chain of continuations, each frame named by its
  definition's shown name (`def S @"name"`, or `apply @"name"` for a local
  function) and the position it will resume at.
- **Scopes** are *Locals* (each shown name in scope, with its type and
  value, expandable into a constructor's fields, a record's, a list's
  elements), *Handlers* (the effect handlers in force, innermost first, by
  their effects' symbols and operations), and *Registers* and *Heap*.
- **Hover and `evaluate`** show the value and type of a shown name in scope,
  and nothing larger.
- **Output.** What the program writes is sent as `output` events, since
  standard output is the protocol; reading the console sees the end of input;
  `Process.exit` ends the program, not the adapter.
- **A failure** (a stop of §14.11.2) stops the program as an exception, where
  it failed, to be inspected but not resumed.

**Known gaps** [D-15.4]: a program's first thread operation (a spawn, a
transaction) stops the session with an error saying threads cannot be
debugged yet; conditional breakpoints are accepted and their condition
ignored; there is no stepping backwards and no watching of expressions.

## 15.9 Profiling

**Requirement 15.9.1.** `glade run --profile-to FILE` runs the program as
`glade run` would (Requirement 15.4.1: the same outcome) while sampling
where it is, and writes **folded stacks** to `FILE`: one line for each
distinct stack seen, its frames outermost first, separated by `;`, each
frame a definition's symbol (or `(halt)` for the bottom of the stack), then
a space and how many samples saw it:

```text
(halt);idyll:Main/"#entry";idyll:App@0.1.0/longest 278
```

It samples time, `--sample-hz` times a second (default 1000), or, with
`--sample-every N`, every `N` block entries, which gives a profile of work
that is the same from run to run. After the program's outcome, Glade says on
standard error how many samples it took (a line starting `profile: `) and
where it wrote them (a status line `Profile FILE`). Sampling records stacks
to a bounded depth (`glade::profile::DEPTH`).

**Note.** `idyll run --profile-to` passes these flags; a release build, whose
Silo executable has no sampler, is profiled on Glade.

## 15.10 Environment variables

| variable | read by | meaning | may change the outcome? |
| --- | --- | --- | --- |
| `IDYLL_GLADE` | `idyll` | the `glade` executable to use (§14.13.5) | — |
| `IDYLL_THREADS` | Glade | how many worker threads (default: one per core) | no, beyond §14.14 |
| `IDYLL_LOG` | Glade | `Log.logAt`'s threshold (§14.12.1) | only what reaches standard error |
| `IDYLL_HOME` | Glade | where `~/.idyll` is | no |
| `NO_COLOR` | Glade | no colour in status lines | no |
| `GLADE_CC` | Glade | the C compiler an `aot` build links with | no |
| `GLADE_RUNTIME` | Glade (development builds) | the runtime library an `aot` build links | no |
| `IDYLL_CUT_INLINE`, `IDYLL_CUT_TRMC`, `IDYLL_CUT_GENERIC`, `IDYLL_CUT_IMPURE`, `IDYLL_CUT_FRAMES`, `IDYLL_CUT_COPIES` | the back end | turn the back end's passes off or tune them, to measure them by | **no** (Requirement 15.4.1) |
| `IDYLL_JIT_THRESHOLD`, `IDYLL_JIT_GUESS`, `IDYLL_TRAPS` | Glade | when the JIT compiles | **no** |
| `IDYLL_GC`, `IDYLL_GC_NURSERY`, `IDYLL_GC_TRIGGER`, `IDYLL_GC_MARK_THREADS`, `IDYLL_GC_EVACUATE`, `IDYLL_GC_VERIFY`, `IDYLL_CYCLES` | Glade | the collector's settings and checks | **no** |
| `IDYLL_DUMP_AXCUT` | Glade | every definition's AxCut on standard error | no (standard error only) |

A conforming Glade may read other variables of its own, which must not change
a program's outcome.

## 15.11 How Glade is held to the specification

**Note.** What Glade compiles, the AxCut of each program, is held to
chapter 17 by Idyll's `idyll-eval/tests/axcut.rs` and run on the AxCut
machine by `idyll-eval/tests/machines.rs` (§17.11).

**Note.** Glade's own tests run Idyll's Cut corpus (`tests/corpus`: every
program of Idyll's test corpora and tutorial, with what the reference
interpreter says running it gives) on `glade` (`crates/glade-cli/tests/corpus.rs`),
and on the back end's Cut interpreter and AxCut machine
(`crates/cut/tests/corpus.rs`). Idyll's `idyll-eval/tests/spec.rs` holds
Glade to the reference interpreter on every program of its corpora and every
tutorial session. Where Glade departs from chapter 14, it is recorded in
[divergences/15.md](divergences/15.md): D-15.1 (`Test.fail`'s message is
written quoted), D-15.2 (a kept image is trusted), D-15.3 (a stop's message
is written before standard output is flushed), D-15.4 (the debugger's gaps).

## 15.12 Sources

- Glade's repository (`/home/claude/idyll-org/glade`): `README.md`,
  `docs/CUT.md`; `crates/glade-cli/src/main.rs` (the command line, statuses),
  `cut.rs` (the image, `is_library`, `run_on_glade`), `status.rs`, `cache.rs`,
  `aot.rs`, `samples.rs`, `pgo.rs`; `crates/glade/src/vm.rs` (`native_op`,
  `Test.fail`), `native.rs` (the world's operations), `prims.rs`, `jit.rs`,
  `sched.rs`, `heap.rs`, `profile`; `crates/glade-dap/src/lib.rs` (launch,
  requests, capabilities), `session.rs`; `crates/cut/src/parse.rs`,
  `strip.rs`, `lower.rs`, `trmc.rs`, `inline.rs`, `specialize.rs`;
  `crates/cut-rt/src/thread.rs`.
- AxCut, what Glade compiles: chapter 17 and its sources (§17.13).
- Idyll: `compiler/idyllic/src/runtime.rs`, `docs/DEBUGGER.md`, `TUTORIAL.md`
  (How programs run; Profiles: Glade and Silo; Profiling; Editors and the
  debugger), `idyll-eval/tests/spec.rs`.
- Checked by running `glade 0.1.0-nightly (2026-12-29 2b51d74)` on programs of
  `spec/conformance/14-cut/` and on Cut written by hand (version, unknown
  primitive, unhandled effect, `Test.fail`, a stop after output).
- Audit notes: `audit/std-unsafe.md` (STD-1, item 12 of "What to audit in the
  Glade / Silo runtime repos").
