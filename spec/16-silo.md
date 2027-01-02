# 16. Silo, the native runtime

**Status: draft.** Silo (`silo`, repository idyll-org/Silo) is Idyll's
release runtime. It compiles a program of Cut, through the back end Glade and
Silo share, to LLVM IR, has clang compile and link it with Silo's runtime
library, and gives an ordinary native executable, or a library of exports.
There is no bytecode and no interpreter in what it builds; memory is managed
by reference counting, with a collector only for what can tie a cycle.
`idyll run --release`, `idyll build --release` and `idyll test --release`
use it. This chapter says what a conforming Silo must do beyond chapter 14.
Where it describes how Silo works rather than what it must do, the paragraph
says **Note.**

## 16.1 Conformance

**Requirement 16.1.1.** Silo is a runtime in the sense of §14.1.1: it must
accept every well-formed program of Cut version 0 (§14.6, §14.18), refuse
every text that is not well formed before building it, and every executable
or library it builds must, when run, have the observable outcome §14.16
requires, at every optimisation level, for every target it builds for, and
with or without a profile (§16.5).

**Requirement 16.1.2 (release agrees with debug).** Because both must agree
with the specification (§14.16.1), a program built by Silo and the same
program run by Glade (§15) must have the same observable outcome, up to the
differences §14.16.2 allows. No program may compute a different answer, print
differently, or end differently in a release build than in a debug build.
[D-14.12] records the one primitive whose value differs today.

**Requirement 16.1.3.** Silo must provide every primitive of §14.9, every
runtime operation of §14.12.1 (sockets, the terminal, running programs, calls
into C), threads, channels and transactions (§14.14), and libraries of
exports (§14.15.2, §16.6). Silo answers `Process.covered` with 0: it does not count what a
program reached [D-16.3].

## 16.2 What Silo reads

Silo reads one file of Cut text, version 0, with the back end's reader
(`cut::parse`), removes positions and names (`cut::strip`), and lowers it to
AxCut (§17) with the back end's lowering (`cut::lower::executable`, §17.8.1,
which also refuses a `μ` where a value is wanted, C-Read-Mu): the same
lowering Glade uses, so the two compile one program of AxCut. What it builds of a program
written to be debugged is, to the byte, what it builds of the same program
without positions and names.

## 16.3 The command line

```text
silo run   [-O 0|1|2] [--target TARGET] [--profile-generate | --profile-use PROFILE]
           [--train PROFILE] FILE [-- ARGS...]
silo build [-O 0|1|2] [--target TARGET] [--profile-generate | --profile-use PROFILE] FILE
silo emit  inlined|axcut|llvm [-O 0|1|2] [--target TARGET] [-o FILE] FILE
silo --version
```

### 16.3.1 `silo build`

`silo build FILE` builds an executable of the program, or, for a program
with an export (§14.3.1), a library of its exports, and says where on
standard error (`       Built PATH`). What it makes goes beside the file:

| target | directory | executable | library |
| --- | --- | --- | --- |
| this system | `target/release/native/silo/` | `<name>` (`<name>.exe` on Windows) | `lib<name>.so` (Linux), `lib<name>.dylib` (macOS), `<name>.dll` (Windows) |
| another system | `target/release/native/<triple>/silo/` | the same, as that system names it | the same; `lib<name>.a`, a static library, for iOS |
| a counted build (`--profile-generate`, `--train`) | `instrumented/` under the above | | |

`<name>` is the file's name without its extension. `-O` says how hard clang
optimises (default 2).

### 16.3.2 `silo run`

`silo run FILE -- ARGS` builds the executable as `silo build` does and runs
it with `ARGS` as its arguments, in the directory `silo` was started in, with
standard input, output and error its own; `silo run` ends with the program's
status. A library, or a build for another system, is built and not run (it
says `Built` and ends with status 0).

**Requirement 16.3.2.1 (status and standard error).** The build writes its
account of itself to standard error, in lines of a right-aligned verb and
what it is about (`   Lowering`, `    Linking`, `    Reusing`, `      Built`,
`    Trained`); nothing of the build goes to standard output. Then the
program's output and status are its own, by the table of Requirement
15.3.1.1, except that Silo's account of the build may come first on standard
error. A program that cannot be built (it does not read, is not well formed,
does not lower, clang fails) is said as `error: ` and why, with status 1. An
executable Silo built that a signal ended makes `silo run` say so (`error:
PATH was ended by ...`) and end with status 128 + the signal's number (on
Unix).

### 16.3.3 `silo emit`

`silo emit WHAT FILE` prints `inlined` (the Cut after inlining and tail
recursion modulo context), `axcut`, or `llvm` (each LLVM unit, after the
first under a line `; ---- unit NAME ----`), and builds nothing. **Note.**
Its form is not a contract.

### 16.3.4 Targets

`--target` names what to build for: an architecture of this system
(`aarch64` or `arm64`, `x86_64`, `x86-64` or `amd64`), or one of these
triples:

| triple | system | output |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | Linux | executable or `.so` |
| `x86_64-apple-darwin`, `aarch64-apple-darwin` | macOS | executable or `.dylib` |
| `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | Windows | `.exe` or `.dll` |
| `aarch64-linux-android`, `x86_64-linux-android` | Android | executable or `.so` |
| `aarch64-apple-ios` | iOS (a device) | static `.a` (a library), or an executable |
| `aarch64-apple-ios-sim`, `x86_64-apple-ios` | the iOS simulator | likewise |

Any other name is refused, with this list. What is built for another system
is not run. **Note.** Native code is for x86-64 and AArch64 only.

### 16.3.5 The compiler and the runtime library

**Requirement 16.3.5.1.** Silo compiles with clang 14 or newer: the one
`SILO_CLANG` names, else `clang` on `PATH`. For Android it uses the clang
`SILO_CLANG` names or the NDK's (found by `ANDROID_NDK_HOME`,
`ANDROID_NDK_ROOT`, `ANDROID_NDK_LATEST_HOME` or `ANDROID_NDK`), never the
`clang` on `PATH`, with the API level `SILO_ANDROID_API` (default 24). For
iOS it uses Xcode's SDK (found by `xcrun`), with the oldest iOS
`SILO_IOS_MIN` (default 15.0).

**Requirement 16.3.5.2.** A program is linked with Silo's runtime library
(`libsilo.a`, `silo.lib` on Windows) built for the target: the one
`SILO_RUNTIME` names; else, for this system, the one built into `silo`; else
one beside `silo` (`lib/<triple>/<library>`, `../lib/<library>`, or
`<library>`); else, in a checkout, where `cargo build --release -p silo`
leaves it; else the build stops with "no Silo runtime library for
<triple>". The library must be built from the same sources as `silo`'s code
generator: one built from other sources lacks the symbol the emitted code
refers to (`silo_<fingerprint>`), and the program does not link.

## 16.4 How Silo runs a program

**Note.** This section describes Silo's design (`docs/SILO.md`); beyond
Requirement 16.1.1, the requirements it names and Requirement 16.4.3 at its
end, it imposes nothing, but says where a conforming Silo could go wrong.

- **Linearised, counted.** AxCut is made linear (§17.7): every copy and drop
  of a reference is explicit (`crates/silo-llvm/src/linear.rs`), and counting
  is never atomic, since a block belongs to one thread's heap. A value nothing
  else holds is reused in place (an array updated, a constructor rebuilt in
  the block of the one taken apart): **Requirement 16.4.1.** reuse must never
  be observable (§14.9.9). Only a program that can tie a cycle carries a
  collector for cycles (trial deletion, or concurrent tracing).
- **Calls.** Every definition and method is an LLVM function in the `ghccc`
  convention (`tailcc` on AArch64); jumps and method invocations are tail
  calls; a continuation used only for the call it was made for is the native
  stack.
- **The stack.** `main` runs on a reserved stack of a gibibyte, and every
  other green thread and handler segment on 256 MiB. A program that
  overflows it has exhausted a resource (§14.11.2): on Windows Silo says so
  on standard error.
- **Effects.** Handlers lower as the back end chooses (§15.4.1): heap
  continuations for effects with `@many` operations, evidence passing
  otherwise, and a general clause captures a native stack segment, resumed
  in place at most once.
- **Values do not carry their kind.** A word taken for a pointer is followed:
  a program that breaks §14.6.3 can crash on Silo where it would not on
  Glade.
- **Small words.** A constructor with no fields is the word `tag << 2 | 1`,
  and a big integer (§14.9.1) between −2⁶¹ and 2⁶¹−1 the word `n << 2 | 3`:
  neither is a block, so neither is counted. The arithmetic and comparisons
  of two such words are emitted inline, with overflow checks, and go to the
  runtime only for a block or an answer that does not fit.
- **Threads** run M:N on one worker per core (`IDYLL_THREADS`), with a safe
  point at the entry of every definition and method, where a timer asks a
  thread to give way; a program that never spawns has no scheduler, no safe
  points, and no second OS thread. Blocking calls go to I/O threads, sleeps
  to a timer, as on Glade (§15.5).
- **Units.** A program is compiled as several LLVM modules of about two
  megabytes each, in parallel, beside the executable (`<name>.ll`,
  `<name>.1.ll`, ...; removed unless `SILO_KEEP_IR` is set); an object is
  compiled again only when its unit's text changes (`<name>.units`).
  **Requirement 16.4.2.** Reusing an object must not change the outcome.

**Requirement 16.4.3 (AxCut, made linear).** Silo must compile, for every
program P of Cut it accepts, the program of AxCut that the lowering of
§17.8.1 makes of P (Requirement 17.2.1), made linear as §17.7 says: the
linear form it compiles must hold to the ownership rules of §17.7.3 in every
block that can run, and must erase to that program and compute its outcome
on the machine of §17.6 (Requirement 17.7.5). The lowering must keep Cut's
meaning (Requirement 17.8.2). What Silo adds on top of AxCut is its own: the
linearization (sharing, erasing, borrowed parameters and the copies of
blocks that own them, reuse in place), the LLVM IR, the native stack on
which it keeps the continuations the lowering says are frames, and its
handling of the tables of Requirement 17.8.3. **Note.** The AxCut `silo emit
axcut` prints is the back end's, unchanged (§17.11).

## 16.5 Profile-guided builds

**Requirement 16.5.1.** A build guided by a profile computes the same
outcome as one that is not (Requirement 16.1.1): a profile changes only how
fast the program runs.

- `silo run --train PROFILE FILE -- ARGS` builds the program counted (clang's
  `-fprofile-generate`, under `instrumented/`), runs it with `ARGS` and
  `LLVM_PROFILE_FILE` pointing at a directory of its own, merges what each of
  its processes wrote into `PROFILE` with `llvm-profdata merge` (the one
  beside the clang, or `SILO_PROFDATA`), writes `PROFILE.of` naming the
  program it was made from, says `Trained PROFILE`, and ends with the
  program's status. It refuses a library and a target other than this
  system. A run that writes no profile (killed, or aborted before exiting) is
  an error.
- `--profile-use PROFILE` compiles every unit guided by the profile; a
  profile of an older build guides the functions that did not change, and
  the build says `Guided by PROFILE, a profile of an older build`.
- `--profile-generate` makes the counted build alone, for a run elsewhere.

Counting needs clang's profile runtime and `llvm-profdata`. Only the
program's own code is counted and guided, not the runtime library.

**Note.** `idyll run --release --train` trains into
`target/release/pgo.profdata`, and every later release build of the package
is guided by it (TUTORIAL.md, "Profile-guided release builds").

## 16.6 Libraries of exports

**Requirement 16.6.1.** For a program with exports, Silo builds a library
(§16.3.1) whose exported functions have the ABI of §14.15.3, named as each
export says, and which defines `idyll_failed`, `idyll_failure_message` and
`idyll_failures_quiet` (§14.15.3). Each exported call runs on a segment of
its own, so that a failure in it ends the call and not the host process; the
failure's message is kept for the OS thread that made the call until its next
call. What the failed call returns is unspecified [D-16.4]. Every library also holds a table of its exports by name
(`@silo_exports`), which `Std.Ffi.own ()` uses where the loader cannot find
them (a static library linked into an app, whose names a release build
strips).

**Note.** On iOS an app may load no code from outside itself, so a library
for iOS is static (`lib<name>.a`), linked into the app; on Android it is a
shared `lib<name>.so` the app loads. `idyll build --release --target TRIPLE`
of a package with exports writes it under the package's
`target/<profile>/<triple>/` and prints its path (docs/MOBILE.md) [D-16.1].

## 16.7 Environment variables

| variable | read by | meaning | may change the outcome? |
| --- | --- | --- | --- |
| `IDYLL_SILO` | `idyll` | the `silo` executable to use (§14.13.5) | — |
| `SILO_CLANG` | Silo | the clang to compile and link with | no |
| `SILO_RUNTIME` | Silo | the runtime library to link | no |
| `SILO_ANDROID_API`, `SILO_IOS_MIN` | Silo | the oldest Android API level, iOS version | no |
| `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, `ANDROID_NDK_LATEST_HOME`, `ANDROID_NDK` | Silo | where the NDK is | no |
| `SILO_PROFDATA` | Silo | the `llvm-profdata` to merge with | no |
| `LLVM_PROFILE_FILE` | a counted executable | where it writes its raw profile | no |
| `SILO_KEEP_IR` | Silo | keep the LLVM IR beside the executable | no |
| `IDYLL_SIZES` | Silo | report the modules and definitions that made the most IR | no |
| `IDYLL_THREADS` | an executable | how many worker threads | no, beyond §14.14 |
| `IDYLL_LOG` | an executable | `Log.logAt`'s threshold | only standard error |
| `IDYLL_CUT_INLINE`, `IDYLL_CUT_TRMC`, `IDYLL_CUT_GENERIC`, `IDYLL_NO_REUSE`, `IDYLL_NO_BORROW`, `SILO_CYCLES` (build) | Silo | turn passes off, or choose the cycle collector | **no** |
| `SILO_LEAKS`, `SILO_PRIMS`, `SILO_POISON`, `SILO_MEMORY`, `SILO_SLOW_ALLOC`, `SILO_CYCLES` (run) | an executable | report or check its memory, its primitives, its collector, at exit | no (standard error only) |
| `SILO_PROFILE` | an executable | sample its own stack and write raw addresses to the file named [D-16.2] | no |
| `SILO_OVERFLOW_TRACE` | an executable (Windows) | on a stack overflow, the stack's words that point into the executable | no |

## 16.8 How Silo is held to the specification

**Note.** What Silo compiles is held to chapter 17 by Idyll's
`idyll-eval/tests/axcut.rs`: the AxCut of each program to §17.4, and Silo's
linear form of it (`silo_llvm::linear::program`) to §17.7's ownership rules
(§17.11).

**Note.** Silo's own tests build every program of Idyll's Cut corpus
(`tests/corpus`) with `silo` and hold what it prints, answers and how it
exits to the reference interpreter's answers (`crates/silo-cli/tests/corpus.rs`),
and check that a trained profile guides a build that answers as before
(`crates/silo-cli/tests/pgo.rs`). Idyll's `idyll-eval/tests/spec.rs` runs
the programs that stop or exit on both Glade and Silo, and CI runs the Cut
corpus on both (`scripts/cut-corpus.py`). Every program of
`spec/conformance/14-cut/` was run on `silo 0.1.1-nightly (2026-12-29
4121e10)` for this chapter, with the outcomes Glade gives, but for D-14.8 and
D-16.1.

## 16.9 Sources

- Silo's repository (`/home/claude/idyll-org/silo`): `README.md`,
  `docs/SILO.md`; `crates/silo-cli/src/main.rs` (the command line, `run`,
  `train`), `aot.rs` (targets, triples, clang, the runtime library, output
  names), `cut.rs`, `pgo.rs`, `status.rs` (`exit_code`), `artifacts.rs`;
  `crates/silo-llvm/src/emit.rs` (`c_type`, `export_fn`, `HOST_API`,
  `export_table`, `divide`), `linear.rs`; `crates/silo/src/lib.rs`
  (`silo_export_run`, `silo_failed`, ...), `native.rs`, `prims.rs`,
  `sched.rs`, `profile.rs`, `overflow.rs`, `build.rs`.
- AxCut and its linear form, what Silo compiles: chapter 17 and its sources
  (§17.13).
- Idyll: `TUTORIAL.md` (Compiling to native code; Profiles: Glade and Silo;
  Profile-guided release builds; Calling C), `docs/MOBILE.md`,
  `compiler/idyllic/src/runtime.rs`, `idyll-eval/tests/spec.rs`, `README.md`.
- Checked by running `silo 0.1.1-nightly (2026-12-29 4121e10)`: the
  conformance programs of chapter 14, a library of exports, an unhandled
  effect, `answer str`, and `exit 300`.
