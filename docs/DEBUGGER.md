# The debugger

Idyll's debugger stops a program at a breakpoint, steps it a line at a time
(in, over and out), and shows its call stack, its locals with their Idyll
types, and the effect handlers in force where it stopped. It can also debug
one function, called with arguments typed in. Editors reach it through the
Debug Adapter Protocol (DAP); VS Code's extension drives it with F5.

Meadow had all of this (`meadow dap`, retired with Meadow). Idyll's is the
same debugger, moved to where it now belongs: the part that runs and inspects
a program is Glade's, and Idyll's part is saying where its code came from.

## Three pieces

```
idyll dap ──builds──▶ program.cut (with positions and names) ──▶ glade dap ◀──DAP──▶ editor
```

1. **Idyll writes a program to debug** (`idyllic-cut`). Cut already has
   what a debugger needs (`docs/CUT.md` in Glade, "Positions and names"):
   `source S = "path"` declares a file, `@S:a-b s` says the statement `s`
   was written at bytes `a..b` of it, `x: rep @"name" "type"` says what the
   source calls a binder and its type, and `def S @"name"` what a definition
   is called. Idyll's lowering writes none of these yet. Building for the
   debugger, it writes all of them; building otherwise, it writes what it
   writes now, byte for byte.
2. **Glade debugs a program of Cut** (`glade dap`, a crate `glade-dap` in
   Glade). A debug adapter on standard input and output that takes a Cut
   file, builds it with `cut::lower::debuggable` and
   `glade_codegen::compile_with_debug_info` (nothing inlined, the line,
   scope and register tables kept), and runs it on Glade's interpreter one
   instruction at a time. It knows nothing of Idyll: every name and type it
   shows is one the Cut gave it, so any front end that writes positions gets
   a debugger.
3. **Idyll starts it** (`idyll dap`). It speaks DAP itself only as far as
   `launch`: it builds the program the launch names for debugging, then
   hands the session to `glade dap` (found as `idyll run` finds `glade`)
   with that Cut. VS Code's extension registers the `idyll` debug type and
   runs `idyll dap`.

## Where positions come from

The type checker's `Core` has no source positions; a `Core::Runtime(Note,
e)` is a note for whoever runs the program that means what `e` means. A new
note, `Note::At(file, span)`, carries a position, and the elaborator puts
one where a person expects a step to stop, only when asked to (a flag on the
elaboration, set by a debug-info build):

- a function's body, and a top-level value's;
- a call (an application whose head is not a constructor or a primitive
  the lowering opens up);
- each branch of an `if` and arm of a `match`, and each clause of a
  handler, its `return` clause included;
- a `let` whose right side computes (not a plain value).

The lowering makes each `Note::At` a Cut `@S:a-b` statement around the
statement it lowers to, the file as `source idyll:PKG/"src/Main.idl" =
"/abs/path"` (Std's files under `idyll:Std/...`, at the path of the Std
source the toolchain ships). Every pass that looks at a term's shape looks
through the note, as Glade's Cut passes look through `@`: a debug build of
a program is the same program.

Names come from what the lowering already has: a lambda's or a `let`'s
name hint, and `Note::Binds`' type, printed as Idyll prints a type
(`Int`, `List String`). A binder the program never named (a continuation,
a temporary) gets no name and is not shown. A definition is shown by its
Idyll name, `double` or `Std.List.map`.

## What `glade dap` does

A port of Meadow's `dap/session.rs` and `dap/mod.rs` onto Glade (the same
machine, renamed), reading Cut rather than Meadow's own IR:

- **Breakpoints** by line, moved to the first line at or after with code,
  set before or after launch; and **function breakpoints** by shown name.
- **Steps**: continue, step in, step over, step out, pause. A step stops
  at a *boundary*, the first instruction of a position. Over and out
  compare return continuations (kept current through collections in
  `Vm::pinned`), not frame counts.
- **The stack**, walked down the chain of continuations, each frame by
  its definition's shown name and where it will resume.
- **Scopes**: *Locals* (the shown names in scope, with their types and
  values, expandable into a constructor's fields, a record's, a list's
  elements); *Handlers*, the effect handlers in force, innermost first,
  each by its effect and operations; *Registers* and *Heap*, collapsed,
  for when the shown names are not enough.
- **Debug a function**: a launch may name a definition and give its
  arguments as Cut literals; the program is entered there rather than at
  `main` (`Vm::start_with`).
- **Output**: what the program prints is sent as `output` events, since
  standard output is the protocol; reading the console sees its end.
- **Failures** stop it as an exception, where it failed, inspectable but
  not resumable.

The first version runs one machine with no scheduler, so a program's first
thread operation (`spawn`, `atomically`) stops it with an error saying
threads cannot be debugged yet. Threads are a later step: the scheduler
would have to run each thread a slice at a time and stop all of them at a
breakpoint, which DAP's `threads` request is made for.

Not yet, either: stepping backwards (Glade's `journal` is built for it but
not wired in), conditional breakpoints, and watch expressions beyond a
shown name.

## The bootstrap

`IdyllBoot/`, the compiler written in Idyll, reaches the same debugger the same
way: it writes the same positions and names into its Cut (the same
boundaries, the same `source` symbols, the same shown names), and its
driver's `dap` hands the session to `glade dap` as the Rust driver does.
Everything else is Glade's, so there is nothing more for it to match. The
tests that hold the Rust compiler to its positions (a program's Cut checked
for a position at each boundary above) are what IdyllBoot/'s should pass as well.

## Order of work

1. ✓ This design.
2. ✓ Glade: `glade-dap` and `glade dap`, tested on Cut written by hand (as
   Meadow's `dap_cut.rs` was) and with Meadow's protocol tests ported
   (Glade #3).
3. ✓ Idyll: `Note::At` and the debug-info lowering, tested by the Cut it
   writes and by the same programs compiling to the same Cut without it
   (#117).
4. ✓ Idyll: `idyll dap`, the VS Code extension's debug type and its
   **▶ Debug** link over each top-level function, and an end-to-end test
   that sets a breakpoint in an Idyll file, stops there, and reads a local
   (`idyll-driver/tests/dap.rs`). How `idyll dap` hands over is
   docs/EDITOR.md, section 5.

Next: threads, stepping backwards, and positions in Std and the prelude
(written as the package's are, at the path of the Std source the toolchain
ships), each above.
