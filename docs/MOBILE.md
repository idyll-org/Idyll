# Idyll on phones

Idyll reaches a phone in two ways: the whole toolchain in Termux, on an
Android phone, and Idyll programs built on a desktop into a library or an
executable that an app carries. This is where each stands, and what is left.

What it says of Idyll was checked on 2026-12-25, with the `nightly` and `edge`
releases published that day; what it says of Glade, Silo and idyllup on
2026-12-21 (Glade d8307c2, Silo 9aa6a17, idyllup 6bfeab3). **[V]** = verified
by reading the source, running it, or looking at the release or CI run;
**[I]** = inferred, not tried.

**In one sentence:** Termux on arm64 Android is the target
`aarch64-linux-android`, which `idyll`, `glade` and `silo` are each built for
by their release workflows, experimentally and without being run, and its
archive is in every nightly and edge release; and `idyll build --release
--target <triple>` builds a package with Silo for Android or iOS, for an app
to carry. Neither has run on a phone yet.

## 1. Idyll in Termux, on the phone

Termux on an arm64 phone is `aarch64-linux-android`: Linux's kernel, but
Android's C library (Bionic), so a glibc Linux build does not load there.
Every program in the toolchain needs a build of its own for it: `idyll`, and
the two runtimes it runs programs on, `glade` and `silo`.

### Install

- **idyllup** [V]. `scripts/idyllup-init.sh` picks `aarch64-linux-android`
  when `uname -o` says `Android`, and `idyllup` itself maps
  `("android", "aarch64")` to the same triple (`src/lib.rs`). Its
  `src/lang.rs` lists that triple for Idyll as `Experimental` (a release may
  lack it, and idyllup says so), gives the runtimes the same targets, and
  builds idyllup itself for it. `idyllup install nightly` in Termux installs
  `idyll`, reads the `requires` file in its archive (`release/requires`:
  `glade nightly <day>`, `silo nightly <day>`), installs those runtimes from
  idyll-org/Glade and idyll-org/Silo, and writes `idyll.glade` and
  `idyll.silo` beside `idyll`, which is where `idyll` looks for them first.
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
- **`idyll`** [V]. Idyll's `release.yml` has the same leg, its steps in
  `.github/actions/build`: `cargo build --release --target
  aarch64-linux-android` of `idyll-driver/`, with the NDK's clang as the
  linker and the C compiler, checked with `file` to be an aarch64 binary and
  to carry its version, packaged as `idyll` with `requires`, and as
  `idyll-fmt`, with the smoke tests skipped. The `nightly` and `edge`
  releases of 2026-12-25 carry both,
  `idyll-aarch64-linux-android.tar.gz` and
  `idyll-fmt-aarch64-linux-android.tar.gz`. The stable `v0.1.0-alpha`
  (2026-12-03) has no Android build.

### What runs on the device

All read from the source; none of it has run on a phone.

- **`idyll`** [V, read]: the REPL and the notebooks, `new`, `build`, `run`,
  `test`, `fmt` and the rest, in one executable. It finds each runtime by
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

1. **Silo's clang in Termux.** On an Android host with no NDK and no
   `SILO_CLANG`, Silo could take the `clang` on the path, which is Termux's.
   Until it does, `export SILO_CLANG=clang` belongs in the install steps.
2. **Runtime libraries for the phone targets.** Ship Silo's runtime library
   for each Android and iOS target in Silo's releases, where an installed
   `silo` finds it (`lib/<triple>/` beside it), so that `idyll build
   --target` works from an install without a Silo checkout.
3. **An Android emulator job** in Idyll's CI, on `ubuntu-latest` with KVM
   and `reactivecircus/android-emulator-runner` (API 30, x86_64). No
   x86_64-Android `idyll`, `glade` or `silo` is published, so the job builds
   all three for `x86_64-linux-android` with the runner's NDK. It
   `adb push`es them to `/data/local/tmp` and runs `idyll --version`, then
   `idyll new`, `idyll run` (Glade) and `idyll test` on a new package. It
   also builds an `@export` package with `idyll build --release --target
   x86_64-linux-android` and loads the `.so` from a small C host on the
   emulator. It runs on PRs that touch the driver's runtime or target code,
   or `release.yml`, and by hand.
4. **An iOS job** on `macos-latest`: `idyll build --release --target
   aarch64-apple-ios-sim` of a program, run with `xcrun simctl spawn`, and of
   an `@export` package, linked into a C host. The device triple is built
   but not run.
5. **A real phone.** In Termux: install idyllup, `idyllup install nightly`,
   `pkg install clang git` (and `export SILO_CLANG=clang` until 1 is done),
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
