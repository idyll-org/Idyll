# Idyll on phones

What "Meadow on mobile" is today, what Idyll needs to match it, and a plan
with first steps. Written 2026-12-16 against Meadow `master` 8d8dc28 and Idyll
`master` 7a4bb0f8. **[V]** = verified by reading the source, running it, or
fetching the release; **[I]** = inferred, not tried.

## 1. What Meadow on mobile is

Meadow on a phone takes two separate forms:

### a. Android: the whole toolchain in Termux, on the phone

- **Install** [V]. `curl … meadowup-init.sh | sh` run in Termux. The
  script checks `uname -o` = `Android` and picks `aarch64-linux-android`
  (`scripts/meadowup-init.sh:155-162`); `meadowup` itself maps
  `("android","aarch64")` to the same triple (`installer/src/lib.rs:660-663`).
  README:31-40 tells users to do this. The release notes say
  "macOS / Linux / Android (Termux)" (`release.yml:447`).
- **Artifacts** [V]. `meadow-aarch64-linux-android.tar.gz` and
  `meadowup-aarch64-linux-android` are on both `releases/latest` and
  `nightly` (HTTP 200, checked today). They come from one `release.yml` matrix
  leg: `aarch64-linux-android`, `ubuntu-latest`, `ndk: true`,
  `experimental: true` (`release.yml:134-144`). The leg cross-compiles the
  Rust `meadow` with the runner's NDK (`ANDROID_NDK_LATEST_HOME`, clang for
  API 24 = Android 7, `release.yml:171-182`). It is the Bionic build, because
  a glibc Linux binary does not load on Android (`release.yml:134-140`).
- **Which compiler** [V]. On Android, `meadow` is the **Rust compiler**, not
  MeadowBoot, because MeadowBoot is not built for Android
  (README:46-48, CHANGELOG Unreleased:84-87, `release.yml:387-396`). Its
  release build embeds both runtime libraries, Glade's and Silo's, built for
  its own target (`buildtools/meadow/build.rs:1-18`).
- **What runs on the device** [V, from the README]. "The REPL and `meadow
  run` need nothing else; a `--release` build links a native executable,
  which wants a C compiler: `pkg install clang`" (README:37-40). Glade's JIT
  has Android-specific code: a raw `memfd_create` syscall for Android 7-10
  and a hand-written ARM64 cache flush (`glade/src/jit.rs:707-770`).
  - **Glade**: bytecode and JIT, on the device, needing nothing else.
  - **Silo**: native code, on the device, needing Termux's `clang` to link.
- **Status** [V]. "Experimental until it has run on a phone"
  (`release.yml:140`). No CI job runs the Termux toolchain itself.

### b. Android and iOS as cross targets, for apps (no toolchain on the phone)

- Meadow 0.4.0 (CHANGELOG:1485-1519) added these [V]:
  - `--target aarch64-linux-android | x86_64-linux-android` from any desktop,
    with the NDK (`ANDROID_NDK_HOME` and its aliases, `MEADOW_ANDROID_API`,
    default 24).
  - `--target aarch64-apple-ios | aarch64-apple-ios-sim | x86_64-apple-ios`,
    on a Mac only, with Xcode (`MEADOW_IOS_MIN`, default 15.0).
  - What Silo can build for these targets: an executable, or an `@export`
    library, which is `libName.so` on Android and **static** `libName.a` on
    iOS ("an app loads no code from outside itself").
  - `Std.Ffi.own ()`, which finds a library's exports in a stripped app.
- The MeadowBoot archives carry `lib/aarch64-linux-android/`,
  `lib/x86_64-linux-android/` and, on macOS, the iOS runtimes. The local
  install has the two Android ones in `~/.meadow/bin/lib/` [V].
- **CI** [V]. `.github/workflows/android.yml` runs on ubuntu with KVM and
  the runner's NDK. It builds an x86_64-android `Hello` and a `libLib.so`,
  then runs both with `reactivecircus/android-emulator-runner@v2` (API 30,
  x86_64), using `adb push` to `/data/local/tmp` and `adb shell`.
  `ios.yml` builds the simulator and device targets on `macos-latest` and
  runs them through `xcrun simctl spawn`. Both workflows run only on PRs that
  touch the back end.
- **There is no iOS toolchain on the phone** [V]. No iOS asset exists,
  `meadowup` has no iOS triple, and there is no iOS or Android playground or
  REPL app. No `.gradle`, `.swift`, `.kt`, `AndroidManifest.xml` or
  `.xcodeproj` is in the repo, and ROADMAP.md never mentions phones.
- **Mira** (docs/ANDROID.md, docs/IOS.md) [V] is the real user of form (b).
  A Meadow game script is built ahead of time on a desktop:
  - `scripts/meadow-for.sh … aarch64-linux-android` produces `libDunk.so`,
    loaded with `app.load_bundled_plugin`.
  - On iOS it produces a static `libDunk.a`, linked in through
    `load_linked_plugin`.
  - The apps are packaged with `cargo apk` or `ios/package.sh`. "A phone
    cannot" build scripts while it runs.

### c. Idyll's current place in this

- Meadow's `meadowup` lists Idyll as **`Missing("Android")`**
  (`installer/src/lang.rs:122-130`), and a test pins it
  (`installer/src/toolchains/tests.rs:914`, `lang.rs:496`). The README says so
  at lines 82-87 [V].
- Idyll's releases have no Android asset [V]:
  - `release.yml:64-77` builds x86_64 Linux, x86_64 Windows and arm64 macOS,
    plus experimental x86_64 macOS and arm64 Linux.
  - `gh api` lists the same five triples on `v0.1.0-alpha`, `nightly` and
    `edge`.

**In one sentence:** "Meadow on mobile" is (a) the Rust `meadow`, built
for Bionic and installed by `meadowup` in Termux on arm64 Android, which runs
the REPL and Glade there and Silo with `pkg install clang`, and (b) `--target`
cross builds of Silo programs and libraries for Android (any desktop) and iOS
(a Mac) that apps such as Mira embed.

## 2. What Idyll needs for the same

### Form (a): `idyll` in Termux

*2026-12-21: front/ was removed with Meadow. The Android leg of
`release.yml` now cross-builds the Rust driver (`idyll-driver/`) with
`cargo build --target aarch64-linux-android`, linked by the NDK's clang,
and still skips the smoke tests; the rows below about a front/ build
describe what it replaced.*

| Piece | Today | Needed |
|---|---|---|
| A front/ build for Android | none | `meadow build --release --target aarch64-linux-android` in `front/`, with an NDK. **Tried here, result in §4** |
| Release leg | `release.yml:64-77` | A leg on `ubuntu-latest`: `target: aarch64-linux-android`, `experimental: true`. It installs nightly meadow as the other legs do, sets `ANDROID_NDK_HOME=$ANDROID_NDK_LATEST_HOME`, builds with `--target`, copies `front/target/release/native/aarch64-linux-android/silo/Idyll` (the path android.yml uses) to `idyll`, and skips the smoke tests, which cannot run on the runner. It packages `idyll`+`requires` and `idyll-fmt` |
| `requires` | `meadow nightly 2026-11-27` | Must be met by the **Rust** `meadow` that `meadowup` installs on Android. Its version string has the same form, so the same line should work [I]. Bump it once the first Android nightly is out, if the Rust compiler there lags |
| meadowup | `Missing("Android")` | In **meadow-lang/meadow**: `("aarch64-linux-android", Support::Experimental)` in `IDYLL_TARGETS`, update the two tests, and the README:82-87 sentence. This is a cross-repo PR, and Idyll cannot ship Android alone |
| `meadow` on the device | Rust meadow, Glade + Silo embedded | Nothing more. `idyll run` (debug) runs `meadow cut <file>` on Glade (`Driver.mw:184`). MeadowBoot itself hands `cut` to the Rust back end (`bootstrap/src/Main.mw:1219-1222`), so the Android Rust `meadow cut` is the same code that runs Idyll's Cut on desktops [I, strongly] |
| `--release` / Silo programs | `meadow cut --runtime silo --no-run` (`Driver.mw:907`) | Termux `pkg install clang`, as for Meadow. When no backend was named, Idyll already falls back to Glade with a warning (`Driver.mw:908-914`) |
| REPL | `repl!` from Lingua, LineEditor, `isTerminal` (`Prompt.mw:453,525`) | Termux is a real pty, so raw mode should work [I]. Each entry runs `meadow cut` on Glade, and falls back to the CEK machine if meadow cannot run (`Prompt.mw:216-226`), so the REPL works even with no meadow |
| Git dependencies | Scythe resolver, `~/.idyll/git` | `pkg install git` in Termux [I] |

Desktop assumptions in front/ I checked [V]. None of them blocks Termux:

- `meadowExe` (`Driver.mw:199-217`) uses `IDYLL_MEADOW`, then `idyll.meadow`
  beside `currentExe()`, then `$MEADOW_HOME|$HOME/.meadow/bin/meadow`, then
  `PATH`. Termux sets `HOME`, and `/proc/self/exe` works.
- `idyllHome` (`Driver.mw:384-392`) is `$IDYLL_HOME` or `$HOME/.idyll`.
  It falls back to `.` when neither `HOME` nor `USERPROFILE` is set, which
  happens in an app but not in Termux.
- The REPL's temporary `.cut` file goes in `$TMP`/`$TMPDIR`, else `.`
  (`Prompt.mw:221`). Termux sets `TMPDIR`; an app would not.
- `executableNames`/`libraryNames` (`Driver.mw:341-345`) know `.so`, `.dylib`
  and `.dll`, but not `.a`.

`idyll-driver` (Rust: rustyline, ratatui/crossterm) is the reference driver
and is not what releases ship. Leave it alone. `editors/vscode` does not apply
to phones.

### Form (b): Idyll programs inside apps (as Mira does with Meadow)

*2026-12-21: done in the Rust driver. `idyll build --target <triple>` (a
target implies Silo; `--glade` with one is refused, and so is `idyll run
--target` for any triple but this system's) passes `--target` to `meadow
cut --runtime silo --no-run`, takes what Silo built from
`target/release/native/<triple>/silo/`, and copies it to the package's
`target/<profile>/<triple>/`, named for the target's system: `lib<Name>.so`
on Android, a static `lib<Name>.a` on iOS, `.dylib` on macOS, `<Name>.dll`
on Windows, and an executable `.exe` on Windows only. It prints that path
on standard output. The executable's fingerprint includes the triple. A
package's `@export`s also now survive a build that links compiled packages,
which is how the driver links, so such a package builds into a library. The
rows below are what was planned before.*

- Idyll has **no `--target`**. Its builds go through `meadow cut … --no-run`
  in `out/silo` (`Driver.mw:897-951`), so they are always for the host.
- To match Meadow:
  - `idyll build --release --target <triple>` passes `--target` to that
    `meadow cut`, and copies from `target/release/native/<triple>/silo/`.
  - `libraryNames` learns `lib<Name>.a` for iOS.
  - `os = "android"`/`"ios"` reach whatever `@cfg` Idyll has.
- iOS needs a Mac with Xcode, and the static runtime comes from MeadowBoot's
  macOS archive. There is no on-device Idyll for iOS, just as there is none
  for Meadow.

## 3. Plan

**Phase 0: prove the cross build (no repo changes).** Run
`meadow build --release --target aarch64-linux-android` in a worktree of
front/ with an NDK, then check the binary with `file`/`readelf`. See §4.

**Phase 1: an Android nightly asset, experimental (Idyll PR).**
1. Add the `aarch64-linux-android` leg to `release.yml` as in §2. Gate the
   smoke tests on `matrix.cross != true`, and take the executable from the
   `native/<triple>/silo/` path.
2. Add `.github/workflows/android.yml`, modelled on Meadow's. The emulator
   is x86_64, so also build front with `--target x86_64-linux-android`, then
   in `android-emulator-runner` (API 30):
   - `adb push idyll /data/local/tmp/`;
   - run `idyll --version`;
   - run `idyll check` on a pushed example package;
   - run `IDYLL_REPL_CEK=1 idyll` with input on stdin, or the CEK path of
     `idyll run`, so that no meadow is needed;
   - the full `idyll run` needs an x86_64-android `meadow`, which Meadow does
     not publish. Build the Rust `meadow` from a Meadow checkout with
     `cargo build --release --target x86_64-linux-android` and the NDK, as
     Meadow's release leg does for aarch64. Push it and set `IDYLL_MEADOW`.
   Trigger it on PRs touching `front/src/Driver.mw`, `Prompt.mw`,
   `release.yml` and the workflow file, plus `workflow_dispatch`.
3. README: add Android (Termux, experimental) to the platform sentence.

**Phase 2: meadowup (meadow-lang/meadow PR).** Make the `IDYLL_TARGETS`
entry `Experimental`, update the tests and the README sentence. After that,
`meadowup install idyll` in Termux installs `idyll` with an `idyll.meadow`
that points at the Rust meadow.

**Phase 3: on a real phone.** In Termux:
`curl … meadowup-init.sh | sh`, `pkg install clang git`,
`meadowup install idyll nightly`, then `idyll new Hello && cd Hello && idyll
run`, `idyll` (REPL), `idyll test`, and `idyll run --release`. Record the
results in this file, as Mira's ANDROID.md records phones. Drop
`experimental` once this passes on at least one device.

**Phase 4: cross targets for apps (form b).** Add `--target` to
`idyll build`, `.a` for iOS (both done, 2026-12-21; see form (b) above), an `ios.yml` on `macos-latest` mirroring
Meadow's, and an Idyll `@export` library loaded by a C host on both emulators.
Do this only if someone (Mira?) wants Idyll scripts in an app.

**Smallest first step that runs something on a phone:** the Phase 0 binary,
`adb push`ed or copied into Termux, running `idyll --version` and then the REPL
with `IDYLL_REPL_CEK=1`. That needs no meadow and no meadowup change. Next, add
`meadowup install` (Meadow) in Termux and `IDYLL_MEADOW=~/.meadow/bin/meadow
idyll run`.

## 4. Testing from this container

- There is **no NDK on the image** [V]. r27c downloads from
  `dl.google.com` (≈660 MB) and unpacks in seconds.
- The **local meadow** is MeadowBoot 0.5.0-nightly 2026-12-07, with the
  Android runtimes in `~/.meadow/bin/lib/` [V].
- **Phase 0, tried** in `/tmp/claude-0/s/911750812195/scratchpad/mobile/wt`:
  **it builds** [V]. With
  `ANDROID_NDK_HOME=<ndk r27c>`, `meadow build --release --target
  aarch64-linux-android` in front/ compiled all 13 packages, lowered Idyll for
  Silo and linked it in about 6½ minutes on 4 cores. The binary is
  `target/release/native/aarch64-linux-android/silo/Idyll`: a 123 MB
  aarch64 PIE with debug info, interpreter `/system/bin/linker64`, NEEDED
  only `libdl`/`liblog`/`libm`/`libc`, an Android ident note for API 24, and
  no `GLIBC_` symbols. **No source change was needed** for the cross build.
  It has not been run yet, and stripping it is worth trying.
- **Nothing Android can run here** [V]. There is no `/dev/kvm`, so no
  emulator at usable speed, and no qemu-user. qemu-user would not help
  anyway: a Bionic binary needs `/system/bin/linker64` and Android's libraries.
  Running belongs in GitHub Actions (KVM on `ubuntu-latest`, as Meadow's
  `android.yml` does) or on a phone.

## 5. Risks and unknowns

- **The Rust meadow on Android runs Idyll's Cut** [I]. MeadowBoot uses the
  same Rust back end for `cut`, but this has not been tried. Idyll's Cut
  (rev 13d0d8a) must be what that nightly's `meadow_cut` parses, which
  `requires` already ties together.
- **Silo for Android is "experimental until it has run on a phone"** on
  Meadow's side too. The emulator covers x86_64 only, and no CI runs arm64.
  Whether GitHub's arm runners give KVM to an arm64 emulator is unknown.
- **Size and memory.** front's Silo binary is 123 MB unstripped, and the
  build takes about 6½ min on 4 cores. An old phone may struggle with the
  in-process compile [I].
- **Termux's `clang`** must link against the runtime that Meadow embeds, for
  `--release` [I; README asserts it for Meadow].
- **Glade's JIT** needs `memfd_create` or fallback pages. Android's W^X
  rules apply to apps, not to Termux, so Termux should be fine [I]. An app
  embedding Glade is a different matter, which is why form (b) is Silo only.
- **Cross-repo coupling.** The meadowup change lands in meadow-lang/meadow.
  Until it does, Termux users need `IDYLL_MEADOW` or a manual install.
- **iOS** can never have an on-device toolchain (no JIT, no spawning
  `meadow`), so only form (b) applies there.
