# Vendoring Lingua into IdyllBoot: investigation report

Read-only for the repository: I pushed nothing and opened no PR. The only edits were in a throwaway worktree (`/home/user/idyll-lingua-inv`, from origin/master `eee15e53`, since removed together with its target directories): one temporary `#[ignore]` test, `lingua_trial`, appended to `compiler/idyllic/tests/boot.rs` (text in Appendix A).

Fresh clones are in `/home/user/idyll-org-fresh/`:

- `lingua` at 4d445b1 (BSD-3 LICENSE, #23);
- `Scythe`, `Nettle`, `Pretty`, `Fuzzy`, `Doodle`, `LineEditor`, `Bloom`, `UnicodeWidth` at their main HEADs.

Two trial vendor trees, with every git dependency rewritten to a path dependency, are next to them:

- `vendor-try/`: exactly the revisions in Lingua's `Idyll.lock`;
- `vendor-head/`: Lingua 4d445b1, Scythe 175d539, and every other package at its main HEAD. **This is the set I recommend.**

`vendor-*/TinySyntax/` is a minimal program that uses only `syntax!`. It is the Calc grammar plus `main` printing `drawCalc` of a parse. `vendor-try/Clash/` is a name-clash probe.

Tools: the Rust `idyll` (driver) and `idyllic` were built `--release` from eee15e53. IdyllBoot was built natively by that `idyllic` with Silo, as `boot()` builds it: **10 min 37 s, 2.2 GB peak**.

---

## 0. Bottom line

1. **Vendoring works today on both sides.**
   - The Rust driver builds Lingua and all 8 packages as path-dependency packages. That includes all 6 Lingua examples, with all 11 macros' kinds in use.
   - IdyllBoot's own driver compiles the same graph and runs Lingua's macros on its CEK machine. On `TinySyntax` (`syntax!`) and Lingua's `Calc` example (31 calls: `syntax!`, `lang!`, `pass!`, `database!` and pattern macros), **the expansion is byte-for-byte the Rust compiler's**.
   - Nothing was marked `Beyond`/`(unsupported ..)`. No Std module is missing, and no macro ran out of fuel.
2. **One real mismatch: names made from positions inside macro-written code.**
   - The Cut of `TinySyntax` (5214 lines, Lingua's runtime included) agrees except for 51 lines; Calc's (5218 lines) is the same. What `TinySyntax` prints when run on Glade agrees.
   - All 51 are the made-up name of a `_ = e` let binding: Rust `#_@21695`, IdyllBoot `#_@6247`.
   - Cause: IdyllBoot's parser takes `t.start` from `Macros.readable`'s re-based text, where Rust uses the token's real address. This is a small IdyllBoot fix and a prerequisite for a green differential (§3.3).
3. **Three things the vendoring PR must handle that the old plan did not foresee:**
   - (a) **CI `idyll fmt --check ..` covers every `.idl` in the repository.** At Lingua's *locked* revisions, 7 of the 8 dependencies fail it; at their current HEADs all 9 packages pass fmt and `lint --deny warnings`. So vendor HEADs: Lingua builds and runs against them.
   - (b) **IdyllBoot's own `src/Scythe/Scan.idl` (module `Scythe.Scan`) shadows a `Scythe` dependency.** With a local `Scythe/` module directory, `Scythe.errorAt` fails with "Scythe has no errorAt". `syntax!`'s output names `Scythe.Error` and `Scythe.errorAt` by full path, so IdyllBoot cannot use `syntax!` until its copy goes. It is the same code as the vendored package's, so delete it then (§1.4).
   - (c) **`programs()` walks all of `IdyllBoot/`.** Vendored sources under `IdyllBoot/vendor/` would add 7.6 MB to every per-file pass (Nettle's `src/Cases.idl` alone is 4.3 MB of test data), against 2.7 MB of corpus and IdyllBoot sources today. Exclude `vendor/` (§4.3).
4. **Fuel is not a concern.**
   - On master, the Rust `FUEL` is **200,000,000 per macro call** (`compiler/idyllic/src/macros.rs:35`), not 20e9. IdyllBoot's `Macros.fuel` is the same (`IdyllBoot/src/Macros.idl:64-65`).
   - Both count steps the same way (`boot_runs_out_of_fuel_as_idyll_eval`), so a macro fits IdyllBoot iff it fits Rust, and every Lingua example fits Rust.
   - **Time is the cost:** IdyllBoot expands Calc in 7 min 6 s against Rust's 2 min 25 s.

---

## 1. Vendoring layout

### 1.1 Where

Use `IdyllBoot/vendor/<Package>/`, one package directory each, named after the package (`Lingua`, `Scythe`, `Nettle`, `Pretty`, `Fuzzy`, `Doodle`, `LineEditor`, `Bloom`, `UnicodeWidth`). Each keeps:

- its own `Idyll.toml`, with git dependencies rewritten to `{ path = "../X" }`. Doodle keeps the dependency *name* `Anstyle = { path = "../Bloom" }`; both drivers accept a dependency name that differs from the package name (verified: both resolved and built it).
- `src/` unchanged.
- its licence files, unchanged (§1.3).

Drop each package's `Idyll.lock`, `.github/`, `scripts/` (Rust generators for test tables) and `CLAUDE.md`. Optionally drop `docs/` and `examples/` (Lingua). Keep `README.md`.

Why under `IdyllBoot/` and not a top-level `vendor/`:

- the copies are IdyllBoot's dependencies;
- a top-level `vendor/` would invite the Rust side to use them too;
- `load_package` only reads `IdyllBoot/src` (`compiler/idyllic/src/pipeline.rs:249-286`), so `vendor/` is never compiled into IdyllBoot as modules.

Either location works mechanically. `IdyllBoot/vendor/` needs the `programs()` exclusion (§4.3) and must stay out of the CI lint list's reach, or be lint-clean (§1.5).

Sizes, `.idl` only (lines with tests / test-only lines):

| Package | lines | tests | rev recommended | licence |
|---|---|---|---|---|
| Lingua | 26,753 | 4,323 | 4d445b1 | BSD-3 (Chris) |
| Scythe | 4,259 | 1,169 | 175d539 (Lingua locks 38a2421) | MIT or Apache-2.0 |
| Nettle | 2,974 (+4.3 MB `Cases.idl`) | 509 | 272da4f (lock fb6398b) | MIT (ariadne) + MIT (yansi) |
| UnicodeWidth | 2,450 | 86 | 6b04372 (lock fa8f2d4) | MIT or Apache-2.0; data under the Unicode License |
| Pretty | 1,031 | 288 | 465734a (lock bda3cae) | MIT |
| LineEditor | 982 | 364 | 59d0d95 (lock 95524f6) | BSD-3 |
| Bloom ("Anstyle") | 835 (+0.8 MB `Cases.idl`) | 223 | 6fb8203 (lock 4961a05) | MIT or Apache-2.0 |
| Doodle | 632 | 151 | 657f50d (lock 99600ac) | BSD-3 |
| Fuzzy | 437 | 119 | 23c3488 (lock 69b0590) | BSD-3 |

That is 166 `.idl` files, 7.6 MB with the two `Cases.idl`, 1.9 MB without. Trees at the locked revisions match the lock's `tree` hashes (`git rev-parse <rev>^{tree}`).

**Which revisions.**

- At the locked revisions, `idyll fmt --check` fails in Scythe@38a2421 (`src/Lib.idl`), Nettle (6 files), Pretty (5), Fuzzy (3), Doodle (2), LineEditor (2), Bloom (3) and UnicodeWidth (4). Logs: `scratchpad/fmt-*.txt`.
- At HEAD, all 9 pass `fmt --check` (rc 0) and `idyll lint --deny warnings` (rc 0, 0 warnings, 171 hints in Lingua).
- Lingua 4d445b1 builds against the HEADs, and `TinySyntax` and `Calc` build and run.

So vendor HEADs, pinned in a refresh script. Better still, ask for a Lingua PR running `idyll update`, so its `Idyll.lock` names the same revisions, and vendor exactly that lock.

### 1.2 Path dependencies in both drivers, and the lock file

**Rust driver.**

- `idyll-driver/src/package.rs:15-16`: a bare string or `{ path = … }` is a path dependency.
- `idyll-driver/src/lock.rs:265-271`: `source_id(DepSource::Path(_)) = None`, "A path dependency has none: it is whatever is in that directory, which the lockfile has no way to pin and no business trying to."
- The lock is only rewritten when something was resolved from git (`idyll-driver/src/pipeline.rs:495-514`, `if !resolver.seen.is_empty()`).
- **Verified:** building `vendor-try/Lingua` and `TinySyntax` with only path dependencies wrote no `Idyll.lock`.
- The only path-dependency restriction concerns path dependencies *of git dependencies* (`package.rs:672-686`), which does not apply here.

**IdyllBoot's driver.**

- `IdyllBoot/src/Graph.idl:245-258`: `Path rel` is visited; `Git` → `Beyond ("git dependency …")`.
- **Verified:** `IdyllBoot expand` and `IdyllBoot cut` on `entry …/TinySyntax` resolved, compiled and expanded the whole 10-package graph.

**The pins live elsewhere.** Since the lock records nothing for path dependencies, the vendored revisions belong in the refresh script (as `IdyllBoot/scripts/lexer.sh` pins `SCYTHE_REV`) and in `IdyllBoot/vendor/README.md`.

### 1.3 Licence notices (mirroring `IdyllBoot/src/Scythe/`)

`IdyllBoot/src/Scythe/` keeps `COPYRIGHT`, `LICENSE-MIT` and `LICENSE-APACHE` beside the copied file, and the file header points at them (`IdyllBoot/src/Scythe/Scan.idl:1-9`). Do the same per package, keeping each repository's files byte-for-byte at the package root:

| Package | files to keep |
|---|---|
| Lingua | `LICENSE` (BSD-3, "Copyright (c) 2026, Chris McDearman") |
| Fuzzy, Doodle, LineEditor | `LICENSE` (BSD-3, same holder) |
| Scythe | `COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE` (logos) |
| Nettle | `COPYRIGHT`, `LICENSE` (ariadne MIT), `LICENSE-yansi` (MIT) |
| Pretty | `COPYRIGHT`, `LICENSE` (pretty.rs MIT) |
| Bloom | `COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE` (anstyle) |
| UnicodeWidth | `COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE` (unicode-width) |

Notes:

- UnicodeWidth's `COPYRIGHT` says its width data "is Copyright Unicode, Inc. and distributed under the Unicode License (https://www.unicode.org/license.txt)". That is permissive (not MPL/GPL); the upstream repository carries no copy of that text.
- No MPL or GPL anywhere.
- Add an `IdyllBoot/vendor/README.md` table: package, upstream URL, revision, licence, what was dropped and why.
- Also add a line to `IdyllBoot/README.md`. Idyll's own `LICENSE` is BSD-3 "(c) 2025, Chris McDearman", so the BSD-3 packages need nothing beyond their own files.

### 1.4 IdyllBoot's vendored Scythe vs Lingua's Scythe: share, don't duplicate

**What IdyllBoot has.** `IdyllBoot/src/Scythe/Scan.idl` is 47 lines: `Lexed`, `token`/`start`/`stop`, `Error`/`errorAt`, `stuckAt`, `found`, `ended`, copied from `Scythe.Scan` at 175d539 so that "IdyllBoot builds from its own tree with nothing but Std" (`IdyllBoot/README.md:149-152`). `LexMachine.idl` was generated by Scythe 175d539 (`IdyllBoot/scripts/lexer.sh`, `SCYTHE_REV`).

**Same code.**

- `diff` against `Scythe/src/Scan.idl` shows only omissions (`scan`/`scanFrom`, `foldScan`, the `Yield` variants, `@derive(PartialEq, Debug)`); what was copied is unchanged.
- `Scan.idl` is identical between 38a2421 (Lingua's lock) and 175d539 (`git diff 38a2421 175d539 --stat` touches only `Decl`, `Derive`, `Lib` and `TestsDerive`, all lint and fmt changes).
- So the vendored package at 175d539 is a superset of the copy at the same revision.

**They must not coexist once IdyllBoot uses `syntax!`.** Probe `vendor-try/Clash`: a package depending on `Scythe` (path) with a local `src/Scythe/Scan.idl`.

- `use Scythe.Scan as Scan` silently picks the *local* module.
- `Scythe.errorAt` fails: `Error: Scythe has no errorAt`.
- Without the local module, the same `Scythe.errorAt` resolves (the control run fails only on my own wrong constructor path).
- `syntax!`'s output contains `Scythe.Error` and `Scythe.errorAt` by full path (in the expanded `TinySyntax`: `grep -o 'Scythe\.[A-Za-z.]*'` gives `Scythe.Error`, `Scythe.errorAt`).
- So when IdyllBoot adds `Scythe = { path = "vendor/Scythe" }`, which `syntax!` users need, it must delete `src/Scythe/` and import `Scythe.Scan` from the package.

That also needs the harness to build IdyllBoot through the driver (PR 2). Until then the vendoring PR leaves `src/Scythe/` alone: the two copies do not meet, because IdyllBoot does not depend on the vendored packages yet. Keep the `src/Scythe` notice files until it is deleted.

### 1.5 MACROS.md's "macros must come from a dependency package" rule

`docs/MACROS.md:73`: "the function must come from a package the calling one depends on (v1)". A path dependency is a package in every sense here:

- it is a node of the package graph (`visit` in `package.rs:777ff`, `Graph.idl:visitDeps`);
- it is compiled before the dependent;
- it is passed as a dependency when the call's small program is checked (`macros.rs`, `Macros.idl` steps 2-3).

**Verified on both sides.** `TinySyntax` and `Calc` call `syntax!`/`lang!`/`pass!`/`database!`, imported with `use Lingua (syntax, …)` from a path-dependency `Lingua`, and both compilers expand them identically. The rule only forbids vendoring Lingua *into* `IdyllBoot/src`.

---

## 2. Does Lingua 4d445b1 compile with the Rust `idyll` from origin/master? Yes.

Driver built from eee15e53: `cargo build --release --bin idyll`, 1 min 54 s, 0.9 GB peak. All runs used `-j 1` with `guard-long.sh` (limit 9 GB).

| Build (vendor-try: locked revisions, path dependencies) | result | time | peak RSS |
|---|---|---|---|
| `Lingua` (library + all `Tests*.idl`; 9 packages) | ok | 17.3 s (Lingua 10.2 s, Scythe 3.8 s, Nettle 0.5 s) | 367 MB |
| `examples/Calc` (`syntax!`, `lang!`, `pass!`, `database!`, pattern macros) | ok | 2 min 38 s (Calculator 2 min 25 s, mostly expansion) | 372 MB |
| `examples/Session` | ok | 40 s (example 29.9 s) | 371 MB |
| `examples/Tool` | ok | 18 s (example 7.0 s) | 372 MB |
| `examples/Format` (`format!`) | ok | 38.5 s (example 28.0 s) | 371 MB |
| `examples/Build` (`make!`) | ok | 28.4 s (example 15.5 s) | 368 MB |
| `examples/MiniML` | ok | 4 min 36 s (example 4 min 25 s) | 372 MB |
| `TinySyntax` (`syntax!` only) `idyll run` | ok, prints the tree | 16.2 s (TinySyntax 4.65 s) | 372 MB |
| `TinySyntax` against Scythe 175d539 | ok | 20 s | 371 MB |
| `TinySyntax` on vendor-head (all HEADs) | ok | 22 s | 371 MB |

Notes:

- The driver has **no notion of test-only modules**: every `src/*.idl`, `Tests*.idl` and the 4.3 MB `Nettle/src/Cases.idl` included, is compiled whenever a package is a dependency. It costs little on Rust (Nettle 0.5 s); it matters for IdyllBoot (§3) and for `programs()` (§4.3).
- I did not run Lingua's `idyll test` suite (CI gives it 60 minutes; the question was compilation). Every macro use in its examples expanded and checked.
- `syntax!` alone is cheap on Rust: TinySyntax compiles in 4.65 s.

---

## 3. Does IdyllBoot compile Lingua and a `syntax!` program? Yes, with one mismatch to fix

### 3.1 Runs

`IdyllBoot` was built natively by the Rust `idyllic`, as `boot()` does: 636.8 s, 2.2 GB peak.

| Run | result | time | peak RSS |
|---|---|---|---|
| `IdyllBoot expand` on `entry …/vendor-try/TinySyntax` | full expansion, no `Beyond`, no error | 155 s | 499 MB |
| `IdyllBoot expand` on `entry …/vendor-try/Lingua/examples/Calc` | 31 files written (`lang!`×9, `syntax!`, `pass!`×12, `database!`, 9 pattern macros), no `Beyond`, no error | 426 s | 541 MB |

Differential, `lingua_trial` (Appendix A), with `IDYLL_BOOT_BUILT`, compared by the harness's own `expand_case` and `driver::cut_case`:

| Cases | pass | outcome | wall |
|---|---|---|---|
| vendor-try/TinySyntax | `expand` | **agree**, byte for byte | 202 s |
| vendor-try/TinySyntax | `cut` | **differ: 51 of 5214 lines** (§3.3) | 181 s |
| vendor-head/TinySyntax + vendor-head/Lingua/examples/Calc | `expand` | **agree**, both | 861 s |
| vendor-head/TinySyntax + vendor-head/Lingua/examples/Calc | `cut` | **both differ, each in 51 lines, all of them §3.3's names** | 656 s |
| vendor-head/TinySyntax + vendor-head/Lingua/examples/Calc | `runcase` (run on Glade) | **agree** (TinySyntax prints the same tree; Calc is a library) | 560 s |

So IdyllBoot's checker covers all of Lingua and its 8 dependencies: threads, STM, JSON, Process, Terminal, `Std.Elab`, `Std.Macro`, records, effects. It compiled the whole graph with no error and no `(unsupported ..)`. Lingua's whole runtime that `TinySyntax` reaches lowers to the same Cut except the names in §3.3.

### 3.2 `Beyond`, missing Std, fuel

- **`Beyond`.** The remaining `Beyond`s in IdyllBoot are `@export` (`Build.idl:417`, `Macros.idl:1105`), git dependencies (`Graph.idl:245`) and "Std, which does not compile here". Lingua uses none of them.
  - The old plan's wall, "`Build.idl:179` makes any macro `Beyond`", is gone: it is now `Expanded.Beyond w` only for those causes (`Build.idl:198`, `Macros.idl:1422`).
- **Std.** Lingua and its dependencies use 41 Std modules (`Std.Thread`, `Stm`, `Json`, `Process`, `Terminal`, `Console`, `Elab.*`, `Macro`, `Path`, `Stream`, `Yield` …). IdyllBoot compiles all of `lib/Std/src` from `StdSources.idl` (80 `includeStr`s), so none is missing.
- **Fuel.**
  - Rust `FUEL = 200_000_000` per macro call (`macros.rs:35`); derives `2_000_000_000` (`derive.rs:36`).
  - IdyllBoot: `Macros.fuel = 200000000` (`Macros.idl:64-65`); `Derives.deriveFuel = 2000000000` (`Derives.idl:57-58`).
  - The step count is held equal (`boot_runs_out_of_fuel_as_idyll_eval`), so the limits are identical in effect.
  - The "20e9" in the brief is stale: commit b9ce0158 "Bound the work a package's macros and derives may do".
  - Every Lingua example expands under Rust's limits, so they fit IdyllBoot's.
- **Memory watch.** Rust stops a run at +2 GiB RSS (`macros.rs:52`). IdyllBoot's runs peaked at 0.5 GB.

### 3.3 The mismatch: names made from a position, in macro-written code

From the trial, first difference at line 1287:

```
here    idyll:TinySyntax@0.1.0/lingua_Calc_tok(v_2305, "expected `int_number`"; μ̃ v___21695_2303: unit.
theirs  idyll:TinySyntax@0.1.0/lingua_Calc_tok(v_2305, "expected `int_number`"; μ̃ v___6247_2303: unit.
```

All 51 differing lines differ only in such `v___<n>_<u>` names: after `sed -E 's/v___[0-9]+_/v___N_/g'` on both dumps, `diff` is empty. Dumps: `scratchpad/lv-cut-rust.txt`, `scratchpad/lv-cut-boot.txt`.

**The name.** It is the parser's for `_ = e` in a `let` block, which `syntax!` writes a great deal of (`_ = (lingua_Calc_tok …)`):

- `compiler/idyllic-parser/src/lib.rs:2742-2747`: `format!("#_@{}", in_file(s.start))`;
- `in_file` (`lib.rs:601-604`) is `at - BASE` plus `WITHIN`.

**Rust.** The spliced tokens keep their real addresses (expanded file base 15128 + offset 6567 = 21695; the module's `BASE` is 0).

**IdyllBoot.**

- `Front.parsedLaid` parses the tokens of `Macros.readable` (`Macros.idl:1517-1554`), which re-bases every token into a synthetic text: "each token what it says, the next a space after it".
- `Parse.here` (`Parse.idl:253-258`) then takes `t.start` in that text: 6247.

**Fix (IdyllBoot only).** Carry each token's real start through `readable`, e.g. a field of `Tok` or a parallel vector, and use it in `here`/`hereNamed`/`hereWithin`. The same applies to the other position-made names that go through `here`: `#match@`, `#section@`, `#instance@` (`lib.rs:1611, 2198, 2781`).

**Why the corpus missed it.** The 8 macro programs of `boot_expands_macros_as_this_compiler_does` and `boot_builds_as_the_driver_does` have no such forms in macro output.

**The cases that would catch it.** Add a case to `expand_cases`/`cut_cases` with a macro writing `let { _ = e }`, a section and an `\case`. Make the IdyllBoot fix a tiny PR of its own before or with the vendoring PR (§6, PR 1a).

### 3.4 Calc's Cut

`lingua-Calc` (vendor-head) gives a Cut of 5218 lines. 51 lines differ, the first at line 1287 (`v___61450_2303` here, `v___6486_2303` in IdyllBoot's). With the same normalisation the `diff` is empty, so Calc's Cut has the §3.3 names as its only difference too. Dumps: `scratchpad/lv-cut-calc-rust.txt`, `scratchpad/lv-cut-calc-boot.txt`.

After PR 1a, expect `expand`, `cut` and `runcase` all green on both programs. That is my inference from the normalised diffs: the fix is not written.

---

## 4. Harness

### 4.1 How boot.rs builds IdyllBoot today

**`boot()`** (`compiler/idyllic/tests/boot.rs:32-66`):

- runs `CARGO_BIN_EXE_idyllic IdyllBoot -o IdyllBoot/target/IdyllBoot`;
- or uses `IDYLL_BOOT_BUILT`.

**CI** builds the same way: `scripts/boot-tests.sh` `build()` runs `"$root/target/debug/idyllic" "$root/IdyllBoot" -o "$dir/IdyllBoot"`.

**`idyllic <dir>`** reads the package with `pipeline::load_package` (`compiler/idyllic/src/pipeline.rs:249-286`):

- name and version from `[package]` (`manifest_field`), modules from `src/`;
- **`[dependencies]` is never read**, so it compiles against Std only.

Therefore:

- **Vendoring alone changes nothing** as long as no IdyllBoot module `use`s Lingua. A `[dependencies]` entry in `IdyllBoot/Idyll.toml` would even be ignored.
- **The moment a module says `use Lingua (syntax)`**, `idyllic IdyllBoot` fails with an unknown package.

### 4.2 What must change (PR 2)

**(a) Build IdyllBoot through the driver's pipeline.** `compiler/idyllic` already dev-depends on `idyll-driver` (`compiler/idyllic/Cargo.toml:37-41`), and the tests already use it (`driver::built`, `idyll::pipeline::expansions`). In `boot()`:

```rust
let (entry, config) = driver::build_config(&format!("entry {}\nrelease\n", dir.display()));
let out = idyll::pipeline::build(&entry, config, &plain());   // resolves path deps, runs macros/derives
let linked = idyllic::pipeline::lower_compiled(&out.packages(), &plain(), false);
idyll::native::compile(linked.cut.as_deref()?, &exe, None)     // silo build, as native.rs does
```

`driver::cut_case` already does the first two lines (`support/driver.rs:1561-1571`).

- `scripts/boot-tests.sh build` needs the same. Either run the built `idyll`:

  ```
  cargo run --release --manifest-path idyll-driver/Cargo.toml -- build --release IdyllBoot
  ```

  then copy `IdyllBoot/target/release/IdyllBoot`; or add a tiny `--build-boot DIR` mode to the test binary and call that, so CI and `cargo test` share one path.
- Keep the old `idyllic IdyllBoot` path only if a dependency-free IdyllBoot is wanted (old open question 11). I'd retire it once IdyllBoot depends on Lingua.
- Check first that the driver's Cut of IdyllBoot equals `idyllic`'s while IdyllBoot has no dependencies, which it should: `boot_builds_as_the_driver_does` already holds dependency-free packages equal. Time it: `idyllic IdyllBoot` took 10 min 37 s here.
- The driver writes `IdyllBoot/target/release/…` and its incremental cache under `IdyllBoot/target/` (gitignored). Dependency packages' `.ipk` caches go under the *root's* `target/debug/incremental/` (seen: `TinySyntax/target/debug/incremental/Bloom@0.2.1.ipk`), so `vendor/` stays clean.

**(b) IdyllBoot building itself.** Nothing in boot.rs builds IdyllBoot *with* IdyllBoot today:

- `programs()` treats each file as a lone program `Main` over Std (`support/differential.rs:729-734`). IdyllBoot's modules that `use` siblings are `(error)` to both sides past parsing.
- `cut_cases` covers `examples/` and `bench/` only (`support/driver.rs:1601-1640`).

So "IdyllBoot compiles its own sources" means lex and parse of each file. A module with an unexpanded `syntax! { … }` will lex identically and parse to `(error)` on both sides, which agrees. A true self-build test (`IdyllBoot cut` on `entry IdyllBoot`) is new work. On today's numbers it would be long: Std plus 36k lines plus 40k of vendor, plus expansion at about 3× Rust's time. It belongs with self-hosting, not here.

**(c) Driver-model differentials pick vendored manifests up automatically.** `repo_packages` (`support/driver.rs:1358-1365`) walks every `Idyll.toml` in the repository, so `manifest`, `resolve` and `workspace` cases gain 9 packages (16 if Lingua's examples and `scripts/Generate` are kept). Those are cheap. `manifest-repo-NN` numbering shifts, which is harmless.

### 4.3 The corpus: exclude vendored sources

`programs()` (`boot.rs:78-97`) uses `idl_files(&repo.join("IdyllBoot"))`, and `idl_files` (`support/differential.rs:74-86`) skips only `target` and `build`.

| What `programs()` reads | bytes |
|---|---|
| IdyllBoot `.idl` (59 files) | 2.36 MB |
| corpus `.txt` | 0.36 MB |
| **vendor (166 files)** | **7.61 MB** (1.88 MB without the two `Cases.idl`) |

- Every per-file pass (`tokens`, `kinds`, `parse`, `rename`, `scc`, `types`, `link`, `lower`, `held`, `evaluate` …) would read about 3.8× the bytes it reads now, or about 1.7× without the `Cases` files.
- Most vendored files `use` their own package and stop at `(error)` after parsing. Even so, lex and parse alone over 4.3 MB of string literals in Nettle's `Cases.idl`, on IdyllBoot, in each of the test's passes, would add a large fraction to the ~45-minute suite.
- **Recommendation:**
  - skip `vendor` in `programs()` (one line: `files.retain(|f| !f.components().any(|c| c.as_os_str() == "vendor"))`, or teach `idl_files` to skip it);
  - cover Lingua by build-level cases instead (§6). A `syntax!` program's `expand`/`cut`/`runcase` cases exercise Lingua's runtime through IdyllBoot's checker and lowering in one build each.
- If per-file coverage of vendored code is wanted later, add one opt-in test with lex and parse only, leaving out `Cases.idl`.

**What the new cases cost** (measured, single cases, IdyllBoot side dominant):

| Case | per pass |
|---|---|
| `TinySyntax` | `expand` ~3.4 min, `cut` ~3 min |
| `Calc` | `expand` ~7 min (861 s with Tiny, both sides) |

So a `TinySyntax`-only addition costs about 6-7 minutes across `expand` + `cut` (+ `runcase`, about the same again). Most of that is IdyllBoot re-compiling Std and the 9 packages for *each* pass and case.

- Put the cases in one test, `boot_builds_with_lingua_as_the_driver_does`, so it is one row for `scripts/boot-tests.sh` to place.
- Leave Calc out of the default run (or `#[ignore]`) until IdyllBoot is faster.
- A cheaper variant: one `TinySyntax` case in the existing `expand_cases`/`cut_cases`/run cases, adding about 10 min of CPU spread over the three CI parts. Do this only once §3.3 is fixed.

---

## 5. Do Lingua's gaps block writing Idyll's grammar (`tree.rs`) as a `syntax!`?

They do not block it, but the missing `context` section and fixed-text token entries (DESIGN.md "Not in the port yet", `docs/DESIGN.md:68-75`, and the note at l.126) push work into the hand-written fold (`lexer T`'s `foldT`). One leaf-kind issue needs a Lingua change, or a renaming layer in the JSON writer.

**`compiler/idyllic-format/src/tree.rs` decides by more than k ≤ 4 tokens of kind in these places:**

| Construct | tree.rs | Needs | In Lingua today |
|---|---|---|---|
| soft keywords `record`, `trait`, `instance`, `macro`, `infixl/r/infix` (only before an `Upper`/`Int`/…) | `at_soft` 520, items 640-645, `fixity_at` 1187, `macro_decl_at` 722 | contextual kind | `context` not ported. **Workaround:** the fold kinds them (it sees the next tokens) |
| macro call: name **touching** `!` before a bracket | `macro_call_at` 666-675 (byte adjacency) | adjacency | no token adjacency in grammar. **Workaround:** the fold emits a `MacroName`/`MacroBang` kind |
| macro call is the whole item (scan to the matching bracket, then `;`/`}`) | `call_is_item` 679-695 | unbounded | **Workaround:** fold (bracket counting) |
| body of a macro call: any tokens to the matching bracket | `macro_call` 700-715 | a token-tree rule | expressible: `TT = "(" TT* ")" \| … \| Any`, with `Any` an enum of every non-bracket token |
| `trait (Eq a) => K a where` vs an equation `trait (Just x) = …` (scan to `where`/`=`) | `wanting_at` 655-661 | unbounded | fold, or a cover rule decided after the fact |
| `@pub` on the line above a `use`, with no comment between | `at_pub_use` 1004-1012, `after_attr` 1015ff | unbounded, and **looks at trivia** | fold only (Lingua's parser does not see trivia) |
| `...` as a token | 848 (`OpIdent` text) | fixed-text entry | not ported. **Workaround:** fold kinds it |
| `-1` as one leaf | EDITOR.md l.122 | lexing | fold merges |
| layout `VLBrace`/`VSemi`/`VRBrace`: read by rules (`LaidSemi` holds a `VSemi`) yet `"trivia": true` in JSON | tree.rs 605-625; EDITOR.md l.87-90 | — | fine: make them grammar tokens, not `trivia`, and let the JSON writer flag them by kind |
| user fixities | `op`/`Chain` read flat | flat chain | fine (static Pratt only for the fixed ones; chains stay flat, as tree.rs has them) |

**The real conflict is leaf kinds.** `idyll-tree/1` says a leaf's kind is its token's, and "`record`, `trait`, … are keywords only where the grammar says, and are `LowerIdent`s" (`docs/EDITOR.md:114-130`). If the fold re-kinds them (`RecordKw`, `MacroName`, `Ellipsis`), the generated `displayX` names the new kind, and the JSON differs. Two ways out:

- (i) **Lingua PR:** port fixed-text token entries (`"record" as RecordWord = LowerIdent "record"`) with a display name, plus `context`. That is what front/ used; DESIGN.md already specifies both.
- (ii) **The boot JSON writer** maps the private kinds back to `LowerIdent`/`OpIdent` by a table. This is cheap and needs no Lingua change.

Decision 6 (Lingua's tree wins on broken input) frees the error-recovery side, but those programs need the Rust `tree.rs` change and a format bump. Accepted programs can be held byte-for-byte now.

**Verdict.** Not blocked. Do the first tooling stage with the fold-plus-(ii) approach, and propose (i) to Lingua in parallel. I did not write the grammar; the table above is from reading `tree.rs` (1602 lines) and DESIGN.md.

---

## 6. Plan, as separate PRs

**PR 0 (Lingua repo, optional but cleaner): `idyll update`.** Move Lingua's lock to the dependency HEADs above (all fmt- and lint-clean), so the vendored set equals a tested Lingua lock. Otherwise vendor HEADs pinned by our script.

**PR 1a (Idyll, small): position-made names in macro-written code.**

- Carry the real token start through `Macros.readable`; use it in `Parse.here` (§3.3).
- Tests: new `driver::expand_cases` and cut and run cases whose macro writes `let` with `_ = e`, a section `(+ 1)`, a `\case`/match lambda and an unnamed instance. They fail before the fix: `boot_expands_macros_as_this_compiler_does`, `boot_builds_as_the_driver_does`, `boot_runs_as_the_driver_does`.

**PR 1 (Idyll): vendor Lingua and its 8 packages.** Contents:

1. `IdyllBoot/vendor/{Lingua,Scythe,Nettle,Pretty,Fuzzy,Doodle,LineEditor,Bloom,UnicodeWidth}/`:
   - `Idyll.toml` with path dependencies (Doodle: `Anstyle = { path = "../Bloom" }`);
   - `src/` byte-for-byte;
   - licence files byte-for-byte (§1.3);
   - README. No `Idyll.lock`, `.github`, `scripts`, `CLAUDE.md`.
2. `IdyllBoot/vendor/README.md`: upstream, revision, licence, dropped files, how to refresh.
3. `IdyllBoot/scripts/vendor.sh [--check]`, in the style of `lexer.sh`:
   - pins one revision per package;
   - clones, `git archive`s, rewrites dependencies to paths, deletes the dropped files;
   - `--check` diffs against the tree.
   - Not run by `cargo test` (needs the network); run by hand when pins move.
4. `programs()` skips `vendor/` (§4.3).
5. **New test** `boot_builds_with_lingua_as_the_driver_does` in boot.rs:
   - writes `TinySyntax` (a `Tokens.idl` generated by Scythe, plus a `syntax!` grammar and a `main` printing `drawCalc`) into a `DriverTree` temp dir, with `Lingua = { path = "<repo>/IdyllBoot/vendor/Lingua" }` and `Scythe = { path = "<repo>/IdyllBoot/vendor/Scythe" }`;
   - `agree_on` it for `expand` (`expand_case`), `cut` (`driver::cut_case`) and `runcase` (`driver::run_case`).
   - It needs PR 1a for `cut`; `expand` and `runcase` already agree. Calc is optional: about 15 more minutes.
6. Optionally a cheap Rust-only driver test (`idyll-driver/tests/`) that every vendored package and Lingua example builds. That is the guard against a vendor bump breaking with the Rust compiler. Lingua's own `idyll test` is too slow for our CI.
7. Docs: `IdyllBoot/README.md` (a row in the table; licences), `ROADMAP.md`.

**What PR 1 proves:**

- the copies are complete and licence-clean;
- the Rust driver builds Lingua from them;
- IdyllBoot's driver resolves the same 10-package path graph, checks Lingua's 40k lines and runs `syntax!` on its CEK machine to the same tokens;
- lowered, it is the same Cut and the same output as the Rust compiler.

That is the whole "IdyllBoot can use Lingua" story minus IdyllBoot itself depending on it. CI fmt and lint stay green with the HEAD revisions (verified on `vendor-head/`). The lint list names `../IdyllBoot`, so the vendored code is linted too: verified 0 warnings.

**PR 2 (Idyll): build IdyllBoot through the driver** (§4.2a).

- `boot()` and `scripts/boot-tests.sh build` use `idyll::pipeline::build --release` plus `native::compile`.
- Still no dependency in `IdyllBoot/Idyll.toml`; prove the Cut is unchanged and time it.
- Then add `Lingua` and `Scythe` path dependencies to `IdyllBoot/Idyll.toml`.
- Delete `IdyllBoot/src/Scythe/`, make `Lex.idl` use the `Scythe` package's `Scythe.Scan`, and point `LexMachine.idl`'s header at `vendor/Scythe` (§1.4).
- Tests: the whole boot suite unchanged (all 41 tests); the build time recorded in the PR.

**PR 3 (Idyll): first Lingua-based tooling stage, the editor tree.**

- `IdyllBoot/src/Tree.idl`: a trivia-keeping fold over IdyllBoot's lexer and layout (Whitespace, Comment, `VLBrace`/`VSemi`/`VRBrace`, soft keywords and macro names kinded by the fold, `-1` merged), plus `syntax! { pub Idyll … }` ported rule for rule from `tree.rs`, plus a JSON writer for `idyll-tree/1` mapping private kinds back (§5).
- `IdyllBoot tree FILE` command.
- New differential `boot_trees_as_the_driver_does`: for every *accepted* program of `programs()` and the corpus, IdyllBoot's JSON equals `idyll tree --json`, byte for byte (decision 2: printed output).
  - This is the first IdyllBoot module calling a macro, so its expansion is also covered by `expand`.
  - Refused programs are counted, not compared, until PR 4.
- Expect expansion time: `syntax!` for ~90 rules at k ≤ 4 inside IdyllBoot's machine. TinySyntax's 10 rules took ~2.5 min end-to-end on IdyllBoot, about 4.6 s on Rust. Measure before committing to it per build; an expansion cache would help (MACROS.md *Cost*, not built).

**PR 4 (Idyll, Rust side, decision 6):** change Rust's `tree.rs` on broken programs to Lingua's resilient tree; bump the format to `idyll-tree/2` (Mira reads it); then compare refused programs too.

**Later, in order:** `format!` held to `idyll fmt` byte for byte; the `database!` + `lsp!` session held to `idyll lsp` by parsed JSON (decision 2); `cli!` (help layout free, decision 3); `mcp!`.

**Lingua-side proposals that help but are not blockers:**

- fixed-text token entries and `context` in `syntax!` (§5);
- an expansion-time measurement and cache;
- the resolver lockfile escaping fix already decided.

---

## 7. Blockers and risks

1. **§3.3 position-made names.** It blocks a green `cut` differential for any `syntax!` program. It is a small IdyllBoot fix (PR 1a).
2. **Locked revisions fail CI `fmt --check`.** Vendor the HEADs (verified clean), or get Lingua to `idyll update` first.
3. **`src/Scythe` shadows the `Scythe` package.** Not a blocker for PR 1. It is mandatory in PR 2, before any `syntax!` use in IdyllBoot.
4. **Test time.** Each Lingua build case costs IdyllBoot about 3 min per pass, because it recompiles Std plus 9 packages each time. Keep `vendor/` out of `programs()`, and Calc and other heavy examples out of the default suite.
5. **Build time of IdyllBoot with Lingua.** It is unmeasured until PR 2, since `idyllic` cannot build with dependencies. On Rust, Lingua and its dependencies compile in about 16 s, and IdyllBoot's own cold build is 10.6 min. The added macro expansion of an Idyll `syntax!` is the unknown.
6. **No test-only module exclusion in either driver.** The 5 MB of `Cases.idl` test data is compiled whenever Lingua is a dependency. It is cheap on Rust; on IdyllBoot it is part of the ~2.5 min per build. Dropping `Cases.idl` and `Tests*.idl` from the vendored copies is possible: nothing outside the tests imports them (`grep -l Cases` → only `Tests.idl`). But it makes the copies differ from upstream; record it in `vendor/README.md` if done.

---

## Appendix A: the temporary test (worktree only, not committed)

```rust
#[test]
#[ignore]
fn lingua_trial() {
    let dirs = std::env::var("LINGUA_CASES").expect("LINGUA_CASES");
    let passes = std::env::var("LINGUA_PASSES").unwrap_or_else(|_| "expand,cut,runcase".into());
    let cases: Vec<(String, String)> = dirs.split(',').map(|d| (format!("lingua-{}", d.rsplit('/').next().unwrap()), format!("entry {d}\n"))).collect();
    for pass in passes.split(',') {
        match pass {
            "expand" => agree_on(boot(), &["expand"], &[], &cases, expand_case, trimmed),
            "cut" => agree_on(boot(), &["cut"], &[], &cases, driver::cut_case, trimmed),
            "runcase" => agree_on(boot(), &["runcase"], &[], &cases, |t| driver::run_case(t, &[]), |d| trimmed(d).trim_start_matches('\n').to_string()),
            _ => panic!(),
        }
    }
}
```

Run with `IDYLL_BOOT_BUILT=… LINGUA_CASES=… cargo test -p idyllic --test boot -- --ignored --exact lingua_trial --nocapture`. Test binary build: 1 min 52 s.

## Appendix B: logs (scratchpad)

- `lv-build-driver.log`, `lv-build-idyllic.log`, `lv-build-boot.log`: builds.
- `lv-lingua-build.log`, `lv-calc-build.log`, `lv-ex-*.log`, `lv-tiny-*.log`: Rust builds of Lingua and its examples.
- `lv-boot-expand-tiny.log`, `lv-boot-expand-calc.log`: IdyllBoot expansions.
- `lv-trial-tiny.log`, `lv-trial-tiny-cut.log`, `lv-trial-head.log`: differentials.
- `lv-cut-rust.txt`, `lv-cut-boot.txt`, `lv-expanded-tiny.idl`: the Cut dumps and the expanded `syntax!`.
- `fmt-*.txt`, `lint-*.txt`: fmt and lint.
