# Idyll on phones

Idyll reaches a phone in two ways: the whole toolchain in Termux, on an
Android phone, and Idyll programs built on a desktop into a library or an
executable that an app carries. This is where each stands, and what is left.

Checked 2026-12-21 against Idyll `master` 3de33fd, Glade d8307c2, Silo
9aa6a17 and idyllup 6bfeab3, and against the releases published that day.
**[V]** = verified by reading the source, running it, or looking at the
release or CI run; **[I]** = inferred, not tried.

**In one sentence:** Termux on arm64 Android is the target
`aarch64-linux-android`, which `idyll`, `glade` and `silo` are each built for
by their release workflows, experimentally and without being run; and
`idyll build --release --target <triple>` builds a package with Silo for
Android or iOS, for an app to carry. Neither has run on a phone yet.

## 1. Idyll in Termux, on the phone

Termux on an arm64 phone is `aarch64-linux-android`: Linux's kernel, but
Android's C library (Bionic), so a glibc Linux build does not load there.
Every program in the toolchain needs a build of its own for it: `idyll`, and
the two runtimes it runs programs on, `glade` and `silo`.

### Install

- **idyllup** [V]. `scripts/idyllup-init.sh` picks `aarch64-linux-android`
  when `uname -o` says `Android` (lines 151-157), and `idyllup` itself maps
  `("android", "aarch64")` to the same triple (`src/lib.rs:581-584`). Its
  `src/lang.rs` lists that triple for Idyll as `Experimental` (a release may
  lack it, and idyllup says so), gives the runtimes the same targets, and
  builds idyllup itself for it. `idyllup install nightly` in Termux installs
  `idyll`, reads the `requires` file in its archive (`release/requires`:
  `glade nightly <day>`, `silo nightly <day>`), installs those runtimes from
  idyll-org/Glade and idyll-org/Silo, and writes `idyll.glade` and
  `idyll.silo` beside `idyll`, which is where `idyll` looks for them first.
- **idyllup has no release yet** [V, 2026-12-21]. idyll-org/idyllup has
  published none, so the init script has nothing to download, on a phone or
  anywhere. Until it does, idyllup is built from a checkout with cargo.
- **From source, on the phone** [I, not tried]. `scripts/install.sh`
  recognises Termux in the same way (`host_triple`): with
  `pkg install rust git clang`, it builds `idyll` and `idyllic` with cargo and
  downloads the Android `glade` and `silo` from their nightly releases into
  `~/.idyll/bin`. Building the compiler on a phone will be slow.

### The builds

- **Glade and Silo** [V]. Each one's `.github/workflows/release.yml` has an
  `aarch64-linux-android` leg on `ubuntu-latest`, marked experimental. It
  sets the NDK's clang for API 24 (Android 7, the oldest Termux runs on) as
  the linker, and as `CC_aarch64_linux_android` with the NDK's `llvm-ar` as
  `AR_aarch64_linux_android`, for the C that some dependencies build. The
  smoke test is skipped, because the runner cannot run the binary. Both
  `nightly` releases carry `glade-aarch64-linux-android.tar.gz` and
  `silo-aarch64-linux-android.tar.gz`, and Silo's `edge` does too.
- **`idyll`** [V]. Idyll's `release.yml` has the same leg: `cargo build
  --release --target aarch64-linux-android` of `idyll-driver/`, checked with
  `file` to be an aarch64 binary and to carry its version, packaged as
  `idyll` with `requires`, and as `idyll-fmt`, with the smoke tests skipped.
  **It fails.** It sets only the linker, and `psm` (through `stacker`,
  through `chumsky`, which `idyllic-parser` uses) compiles C with `cc`, which
  then looks for an `aarch64-linux-android-clang` that is not on the path.
  That is why the `edge` release of 7ef51fa has no Android archive. Setting
  `CC_aarch64_linux_android` and `AR_aarch64_linux_android` as Glade's and
  Silo's legs do should be enough [I].
- **The Android archive on `nightly`** [V] is from 2026-12-20 (e7a603a),
  before programs ran on Glade and Silo, and its `requires` names neither.
  It is not the `idyll` this document describes. The first nightly built
  after the leg is fixed replaces it.

### What runs on the device

All read from the source; none of it has run on a phone.

- **`idyll`** [V, read]: the REPL, `new`, `build`, `run`, `test`, `fmt` and
  the rest, in one executable. It finds each runtime by
  `IDYLL_GLADE`/`IDYLL_SILO`, then `idyll.glade`/`idyll.silo` beside it,
  then the executable beside it, then `PATH`. It keeps shared files in
  `$IDYLL_HOME` or `~/.idyll`, and temporary ones in the system's temporary
  directory; Termux sets both `HOME` and `TMPDIR`. Git dependencies need
  `pkg install git` [I].
- **`glade`** [V, read]: `idyll run`, debug builds, tests and the REPL run
  on it, and it needs nothing else installed. Its JIT has Android code of its
  own (`crates/glade/src/jit.rs`): `memfd_create` by a raw system call, since
  Bionic has the function only from Android 11 (API 30), and a hand-written
  ARM64 instruction-cache flush. Its object output links Android's own
  system libraries (`crates/glade/src/codegen/object.rs`).
- **`silo`** [V, read]: `--release` builds, compiled with LLVM and linked by
  clang against the runtime library built into `silo`. A `silo` built for
  Android takes every build it makes to be for Android, and for Android it
  uses the clang that `SILO_CLANG` names or the NDK's, never the `clang` on
  the path (`clang_for` in `crates/silo-cli/src/aot.rs`). Termux has no NDK,
  so a release build there needs `pkg install clang` and `export
  SILO_CLANG=clang`. Whether Termux's clang links with Silo's
  `--target=aarch64-linux-android24` and its runtime library is not known
  [I].

### Status

Experimental in all three repositories, and in idyllup [V]. Nothing has run
on a phone, and no CI job runs any of the three programs on Android, on an
emulator or otherwise [V].

## 2. Idyll programs inside apps

`idyll build --release --target <triple>` builds a package for another system
than the one `idyll` runs on, for an app to carry [V, read from
`idyll-driver/src/target.rs`, `native.rs` and `compiler/idyllic/src/runtime.rs`]:

- **Targets**: `aarch64-linux-android` and `x86_64-linux-android`;
  `aarch64-apple-ios`, `aarch64-apple-ios-sim` and `x86_64-apple-ios`; and
  the desktops (`runtime::TARGETS`). Any other triple is refused with that
  list.
- **Silo only.** A target makes the build Silo's; one asked to be Glade's
  (`--glade`, `--backend glade`, or `backend = "glade"` in `Idyll.toml`) is
  refused, because Glade runs on this system only. `idyll run --target` is
  refused for any triple but this system's.
- **What it does.** The driver writes the package's Cut and runs `silo build
  --target <triple>` on it, takes what Silo made from
  `target/release/native/<triple>/silo/`, and copies it to the package's
  `target/<profile>/<triple>/`. It prints that path on standard output. The
  executable's fingerprint includes the triple, so a build for one system
  does not stand in for another's.
- **What it makes.** A program becomes an executable (`.exe` on Windows
  only). A package that exports functions to C (`@export`) becomes a library
  of them: `lib<Name>.so` on Android and Linux, a static `lib<Name>.a` on
  iOS, where an app loads no code from outside itself, `lib<Name>.dylib` on
  macOS and `<Name>.dll` on Windows.
- **What Silo needs** [V, read from Silo's `aot.rs`]. For Android, the NDK:
  `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, `ANDROID_NDK_LATEST_HOME` or
  `ANDROID_NDK`, or its clang in `SILO_CLANG`; the API level is
  `SILO_ANDROID_API`, 24 by default. For iOS, a Mac with Xcode (`xcrun`
  finds the SDK); the oldest iOS is `SILO_IOS_MIN`, 15.0 by default.
- **The runtime library for the target** [V, read]. A `silo` release carries
  the runtime library for its own system only, built into it. For another
  target, Silo looks in `lib/<triple>/` beside `silo`, at `SILO_RUNTIME`, or
  in a Silo checkout's `target/<triple>/release/`, and otherwise stops with
  "no Silo runtime library for <triple>". The library has to be built from
  the same sources as that `silo`, or the program does not link. So today a
  build for a phone needs `cargo build --release -p silo --target <triple>`
  in a Silo checkout at the commit of the installed `silo`, and
  `SILO_RUNTIME` naming what that made.
- **Tested** [V]: `idyll-driver/tests/runtime.rs` runs the driver against a
  stand-in `silo`, and checks what it is asked and where the library goes.
  No real build of an Idyll package for Android or iOS has run in CI.

The use this is for is a plugin for Mira: a library of `@export` functions,
as `bindings/MiraCounter` is, loaded by the app as a `.so` on Android and linked in
as a static `.a` on iOS.

## 3. What is left

1. **Fix the Android leg of Idyll's release build.** Set
   `CC_aarch64_linux_android` and `AR_aarch64_linux_android` from the NDK, as
   Glade and Silo do. Then `nightly` and `edge` carry
   `idyll-aarch64-linux-android.tar.gz`, and `idyllup install nightly` in
   Termux has all three programs to install.
2. **Publish idyllup** (idyll-org/idyllup), so that its init script works,
   in Termux as elsewhere.
3. **Silo's clang in Termux.** On an Android host with no NDK and no
   `SILO_CLANG`, Silo could take the `clang` on the path, which is Termux's.
   Until it does, `export SILO_CLANG=clang` belongs in the install steps.
4. **Runtime libraries for the phone targets.** Ship Silo's runtime library
   for each Android and iOS target in Silo's releases, where an installed
   `silo` finds it (`lib/<triple>/` beside it), so that `idyll build
   --target` works from an install without a Silo checkout.
5. **An Android emulator job** in Idyll's CI, on `ubuntu-latest` with KVM
   and `reactivecircus/android-emulator-runner` (API 30, x86_64). No
   x86_64-Android `idyll`, `glade` or `silo` is published, so the job builds
   all three for `x86_64-linux-android` with the runner's NDK. It
   `adb push`es them to `/data/local/tmp` and runs `idyll --version`, then
   `idyll new`, `idyll run` (Glade) and `idyll test` on a new package. It
   also builds an `@export` package with `idyll build --release --target
   x86_64-linux-android` and loads the `.so` from a small C host on the
   emulator. It runs on PRs that touch the driver's runtime or target code,
   or `release.yml`, and by hand.
6. **An iOS job** on `macos-latest`: `idyll build --release --target
   aarch64-apple-ios-sim` of a program, run with `xcrun simctl spawn`, and of
   an `@export` package, linked into a C host. The device triple is built
   but not run.
7. **A real phone.** In Termux: install idyllup, `idyllup install nightly`,
   `pkg install clang git` (and `export SILO_CLANG=clang` until 3 is done),
   then `idyll new Hello && cd Hello && idyll run`, `idyll` (the REPL),
   `idyll test` and `idyll run --release`. Record the phone, its Android
   version and what passed in this file. Once that passes on one phone, drop
   `experimental` from the Android legs of the three release workflows and
   make the triple `Built` in idyllup.

There is no plan for the toolchain on an iPhone: iOS allows no JIT for
Glade, and no app may start another program such as `silo`. iOS is for apps
only, as in §2.

## 4. Risks and unknowns

- **Bionic.** All three programs build for Android, but none has run on it.
  Failures that only show at run time, such as a missing system call or a
  different C library behaviour, are untested [I].
- **arm64 in CI.** The emulator job covers x86_64 Android only. Whether
  GitHub's arm runners give KVM to an arm64 emulator is not known.
- **Termux's clang with Silo's runtime library**, for `--release` on the
  phone [I].
- **Memory and time** on an older phone, for the compiler, and for building
  from source if that is how it is installed [I].
- **Glade in an app.** Android's W^X rules apply to apps, not to Termux, so
  Glade's JIT should be fine in Termux [I]. Embedding Glade in an app is
  another matter, which is why builds for apps are Silo's only.
