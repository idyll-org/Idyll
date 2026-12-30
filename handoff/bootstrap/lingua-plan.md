# boot/ on Lingua (`syntax!`, `lang!`, `database!`, `lsp!`, `dap!`, …): findings and plan

This was a read-only investigation. I read:

- Idyll `origin/master` at 1e374cae, in a temporary worktree (`/home/user/idyll-lingua`, removed afterwards);
- shallow clones under `/home/user/idyll-org/` of:
  - `lingua` b700142 (2026-12-22);
  - `scythe` 07532d4;
  - `Nettle` 806287b, `Pretty` f5c92cd, `Fuzzy` 69b0590, `Doodle` 79dd286, `LineEditor` 99ca68f, `Bloom` 4961a05 and `UnicodeWidth` fa8f2d4.

I edited nothing, built nothing and pushed nothing. I ran no cargo and no `idyll`. I could not reach the GitHub API for idyll-org/lingua from this session, so I have no PR or issue data.

## 0. Bottom line

1. **Lingua is the framework front/ was built on.** front/ was the previous Idyll compiler, written in Meadow on Meadow's Lingua.
   - Its grammar was a `syntax!` and its IRs were `lang!`s.
   - Its passes were `pass!`es, its language server was a `database!` plus an `lsp!`, and its agent was an `mcp!`.
   - Its REPL was a `repl!`, its command line a `cli!`, its build a `make!`, and its formatter a `format!`.
   - It agreed with the Rust compiler pass by pass on 1082 programs.

   So the request means "boot/ goes back to front/'s architecture, in Idyll". The precedent shows it can be done. It also shows where the seams are (§2).
2. **The Rust editor tree and formatter are already Lingua-shaped.**
   - `idyllic-format/src/tree.rs` says it is "front/'s grammar (`front/src/Syntax.mw`), rule for rule, and what `syntax!` makes of it", with trivia placed "where Lingua puts it". `idyll tree` serves it.
   - `idyllic-format` is front/'s `format!` written again by hand.
   - These two are where `syntax!` and `format!` fit with no change to the Rust side.
3. **A `syntax!` parser cannot simply replace `Parse.idl`.**
   - Lingua writes an LL(k ≤ 4) parser that never backtracks. It has resilient recovery and a Pratt loop.
   - `idyllic-parser` is chumsky, which backtracks, and `Parse.idl` copies those semantics exactly.
   - front/ reached parity with a *cover grammar*: one form read for several, then a 3016-line `Surface.mw` of `pass!`es that decides afterwards what it was.
   - That is a rewrite of a finished, parity-held pass. It would also be harder to keep exact once parse *error messages* are compared (on ROADMAP, not yet done; today a refused program dumps `(error)`).
4. **boot/ cannot use any of Lingua's macros today.** Three separate walls:
   - **The Rust build ignores dependencies.** `idyllic <dir>` (`pipeline::load_package`) reads no `[dependencies]`, so `use Lingua.Macros (syntax)` cannot resolve.
   - **Macros must come from a dependency package.** MACROS.md (v1) requires it, so vendoring Lingua *into* `boot/src` does not work for macros. It has to stay a separate package.
   - **boot/'s own compiler expands no macros.** `Build.idl:179` marks any macro call or definition `Beyond`, and boot/ cannot fetch git dependencies. So boot/ could not build itself (self-hosting), whatever the Rust side does.
5. **The way through, in order:**
   1. Vendor Lingua and its 8 packages as **path-dependency packages**, after Lingua gains a LICENSE.
   2. Build boot/ in the harness **with the driver's pipeline**, which `compiler/idyllic` already dev-depends on (`idyll-driver`).
   3. Add a **macro expander to boot/**, held byte for byte to `macros.rs`. This is new and mandatory for self-hosting.

   Only after that can tooling stages be written as Lingua macros. Before it, Lingua's generator (`scripts/generate.sh`, kinds `syntax`/`lingua`/`database` only) can emit plain Idyll. That output names `Lingua.*` by full path, though, so it still needs Lingua as a package.

## 1. What Lingua is

### 1.1 Package, size, maturity

- **Identity.** `name = "Lingua"`, version 0.1.0, about 18.2k lines of library and 3.2k lines of tests in `src/`. Its examples are Calc, Session, Tool, Format, Build and MiniML. It has 12 guides in `docs/`, and `docs/DESIGN.md` runs to 1066 lines.
- **Status.** README: "This port is in progress". It is the Idyll port of Meadow's Lingua, made after Meadow was retired. The runtime and all 11 macros are ported "with the original's tests".
- **Tests and CI.**
  - About 177 `@test`s in the library's `Tests*.idl`, about 381 counting the examples.
  - CI runs `idyll test` on Glade and on Silo (`--release`), plus each example's tests as its own job, with a 60-minute timeout.
  - `fmt --check` is off: `idyll fmt` breaks strings with holes and macro bodies.
- **Known gaps (README, DESIGN §"This port").**
  - MiniML's `bench` cannot run: Glade runs out of memory.
  - `syntax!` lacks its **`context` section** (tokens whose kind depends on neighbours) and fixed-text token entries.
  - `lang!`/`pass!` lack `with set`, `Sort * {…}`, `sub…`, type-parameterised languages, passes rooted at a sort, and string holes in a pass's case.
  - There are no pattern synonyms (readers or pattern macros stand in) and no nested modules (flat names).
  - Nothing is compacted across threads; values are copied.
- **AI disclosure.** Written by agents under Chris's direction.
- **No LICENSE file**, and GitHub shows none. Chris's other own packages (Fuzzy, Doodle, LineEditor) are BSD-3-Clause "Copyright (c) 2026, Chris McDearman", the same licence as Idyll.

### 1.2 What it needs from Idyll

- **Language features.**
  - Procedural macros and bindings (`Std.Macro`: `TokenTree`, `Expand`, `defineAs`/`lookupAs`, `quote!`), which MACROS.md marks v1 built.
  - Effects throughout: `State (Parser k)`, `Report`, the language's own writing effects, `Wire`, `Building`.
- **Std modules.** `Std.Thread`, `Std.Stm`, `Std.Json`, `Std.Process` (git), `Std.Terminal` and `Std.Console`. `Std.Net`, `Std.Tls` and `Std.Http` are also named in its README (PR #87); all of these are on master's `lib/Std/src`.
- **Releases.** CI installs the released `idyll`, which since 2026-12-21 is the Rust driver. So **the Rust driver already expands Lingua's macros**: `macros.rs` runs them on the reference interpreter (`idyll_eval`), with `FUEL = 20e9` steps per call and nesting depth 64.

### 1.3 Every macro and what it writes

All of them are procedural macros. Each is an ordinary Idyll function of type `List TokenTree -> List TokenTree ! Expand`, brought in with `use` and called where a declaration goes, with braces. Each reads its call with parser combinators over token trees (`Lingua.Decl`, `Lingua.Pipe`) and writes code as text with the caller's tokens spliced back at their places (`Lingua.Emit`).

None of them are derives. The only derive involved is Scythe's `@derive(Lexer)`, and Lingua's examples avoid it by using Scythe's generator. Generated code calls Lingua's runtime **by full path** (`Lingua.Lang.columnAt`, `Lingua.Query.*`, `Lingua.Lsp.*`), as MACROS.md's hygiene rule requires.

| Macro (module) | Input | Writes | Runtime it stands on |
|---|---|---|---|
| `syntax!` (`Lingua.Macros`, generator `Lingua.Gen`, 1141 lines) | name, `lexer T` (a type with a `foldT`, whether Scythe's or hand-written), `trivia {…}`, `tokens {"x" = Ctor …}`, `precedence Enum { left/right … postfix P }`, an ungrammar `grammar {…}` | kinds type `Calc`; LL parser (`parseCalc`, `parseCalcTokens`) emitting events into tables; green/red lossless tree; typed AST (`CalcLet`, `asCalcLet`, `calcLetName`…); leaves the implied language for `lang!` via `defineAs` | `Lingua.Parser`, `Build`, `Buf`, `Green`, `Red`, `Look` (lookahead ≤ k), `Ungrammar`, `Ast` |
| `lang!` (`Lingua.Macros`/`Pass`, 1629 lines) | `pub Surface from Calc`, or `pub Core extends Surface Expr - Bin + Prim {…}`, `with reflect` | a language's tables (struct-of-arrays, a slot per node), constructors `newCoreExprPrim`, views and **pattern macros** per production (`coreExprLam!{x,b}`), meta flowing automatically | `Lingua.Lang`, `Table`, `Rewrite`, `Data` |
| `pass!` | `pub lower : Surface -> Core ! E | Bin {…} -> …` (only changed cases), contexts, folds, `from` | a function per sort with the default traversal | as above |
| `database!` (`Lingua.Database`) | `input`/`query`/`persisted query` decls with bodies | a salsa-style DB module: `newSession`, `batchSession`, `parallelSession`, `query…`, `set…`, `snapshot`/`restore` codecs | `Lingua.Query` (925 lines): memo, revalidation, early cutoff, cycles, threads |
| `lsp!` (`Lingua.LspMacro`) | `pub Server "lang" for Session | text = … | diagnostics = … | hover = …` | `serveServer`, `serveServerInTurn` (testable over `Wire`), `tokensServer`, effect aliases | `Lingua.Lsp` (1193 lines): protocol, UTF-16 positions, documents, semantic tokens, folds, selections |
| `dap!` (`Lingua.DapMacro`) | `pub Debugger "lang" | launch | resume | run | breakpoints | frames | scopes | variables | evaluate | output` | `debugDebugger`: a DAP adapter over a *steppable machine written in Idyll* (20,000-step slices) | `Lingua.Dap` (480 lines) |
| `repl!` (`Lingua.ReplMacro`) | over a database: commands, panes, modes | `runPrompt`, `mode…` | `Lingua.Repl` (1325 lines) over LineEditor, Doodle, Fuzzy |
| `cli!` (`Lingua.CliMacro`) | commands, fields, flags | `Spec`, records per command, `askTool`/`argsTool`, help, bash completion | `Lingua.Cli` (746 lines) |
| `mcp!` (`Lingua.McpMacro`) | a database's tools | `toolsAgent`, `answerAgent`, `serveAgent` | `Lingua.Mcp` |
| `format!` (`Lingua.FormatMacro`) | rules per grammar node (`indent`, `group`, `line`, `cut`, `nogroup`…) | `formatStyle`, `indentStyle` | `Lingua.Format` (1048 lines) over Pretty |
| `make!` (`Lingua.MakeMacro`) | `sources`, `manifest`, `compile` | a parallel incremental build over units, profiles, parts, link, lock file | `Lingua.Make` (1403 lines), `Lingua.Resolve` (778 lines: semver, lock files "as Idyll's own driver reads them", git fetch via `Std.Process`) |

Also: `Lingua.Diagnostic` (a `Report` effect, drawn with Nettle) and `Lingua.Rewrite`.

### 1.4 Dependencies

Lingua's `Idyll.lock` pins 8 packages, all git `branch = "main"`. All are pure Idyll. Line counts exclude tests.

| Package (lock name) | What | Lines | Licence |
|---|---|---|---|
| Scythe | port of logos: lexer generator, derive, runtime | 2.5k | MIT OR Apache-2.0 (logos's) |
| Nettle | port of ariadne 0.6.0: diagnostics drawing (+ yansi painting) | 2.6k | MIT (ariadne) + MIT (yansi part) |
| Pretty | port of pretty.rs 0.12.5: Wadler printer | 0.7k | MIT (pretty.rs) |
| Fuzzy | fuzzy ranking for finders | 0.3k | BSD-3, Chris |
| Doodle | terminal cell drawing (panes) | 0.5k | BSD-3, Chris |
| LineEditor | REPL line editor | 0.6k | BSD-3, Chris |
| Anstyle = repo **Bloom** (package name "Bloom", depended on as `Anstyle`) | terminal styles and ANSI (anstyle port) | 0.6k | MIT OR Apache-2.0 |
| UnicodeWidth | char widths (tables) | 2.4k | MIT OR Apache-2.0 |
| **Lingua** | (itself) | 18.2k | **none** |

- **Licences.** All except Lingua are compatible with BSD-3 if the notices are kept (COPYRIGHT and LICENSE files vendored alongside).
- **Size.** Lingua and its dependencies come to about 28.4k lines without tests. boot/ is 36.1k.
- **Which ones boot/ needs.** For syntax and passes alone, boot/ needs only Lingua, Scythe (if used) and Nettle (diagnostics). The others enter through `Repl`, `Format` and `Make`. They are still dependencies of the Lingua *package*, so all of them have to be present for it to compile.

## 2. Mapping onto boot/ and onto the Rust it must match

The differential contract is that each boot pass's dump equals the Rust dump, byte for byte, on about 1938 programs plus corners. That includes boot/'s own sources (`programs()` walks `boot/`), driver builds (Cut byte for byte) and runs.

### 2.1 `syntax!` and lossless trees vs `idyllic-parser` (chumsky) and `editor/tree.rs`

**Two different targets:**

- **(a) The parse dump, against chumsky.**
  - `syntax!` writes a non-backtracking LL(k) parser with recovery sets and a Pratt loop. chumsky backtracks: "an alternative that fails gives way to the next from where it started, however far it got". `validate` errors are given up along with their alternative.
  - The only way to parity is front/'s: a **cover grammar** plus a `pass!` that decides afterwards, as `Surface.mw` did (items as terms, patterns and binders read as terms, flat operator chains grouped later by declared fixities, one `{…}` form).
  - front/ reached "every program agrees", the 626 refusals included. But that comparison was coarse: a refused program dumps `(error)`.
- **(b) `idyll tree`.** Its JSON (`idyll-tree/1`) node kinds are *front/'s `Syntax.mw` rules*, and it places trivia as Lingua does. A `syntax!` port of `Syntax.mw` is the natural thing to hold to it, so **no Rust change** is needed for the shape.

**Concrete conflicts:**

1. **Layout.** `syntax!` takes `lexer T` with a `foldT`. Idyll's layout has to be a hand fold that yields Whitespace and Comment trivia and the virtual `VLBrace`/`VRBrace`/`VSemi`, as front/'s `Layout.foldToken` did. boot/'s `Lex.idl` currently drops whitespace and comments (logos skips), so a trivia-preserving variant is needed.
2. **Contextual keywords.** `record`, `infixl`/`infixr`/`infix` before a number, and possibly `trait`/`instance`. front/ used `syntax!`'s `context` section, which **is not in the Idyll port** (DESIGN.md l.117). This needs a Lingua change, or hand classification inside the fold.
3. **User fixities.** Idyll programs declare operator fixities, and Lingua's `precedence` is static. This is a DESIGN.md open question. Parse flat, then group (front/'s `Fixity.mw`, boot/'s `declared`).
4. **Recovery differs.** Lingua builds a tree with `Error` nodes from recovery sets. `tree.rs` "only ever reads a program the parser has accepted": an item the grammar cannot read becomes an `Error` node of its tokens. On a broken file the two trees will differ, so parity has to be limited to accepted programs, or one side moves.
5. **Spans and errors.** Lingua's `expect` messages and placement are not chumsky's. When ROADMAP's "lexing's and layout's errors, said as the Rust passes say them" and parse-message comparison arrive, a `syntax!` parser would need its own message layer to match chumsky. Alternatively the Rust side adopts Lingua's messages, which means rewriting `idyllic-parser` error reporting.
6. **Recursion limit.** This is an audit item ("no recursion depth limit"). Lingua's generated descent has no depth limit either (only `Look` has 256, at generation time). Mirroring the Rust fix needs a Lingua generator change.
7. **Naming.** Generated enum alternatives are bare constructors (`data CalcExpr = Literal … | Bin …`). That clashes with the constructor-prefix rename's convention and possibly with boot/'s own names. Keep generated code in its own module, or have Lingua prefix them.

**Verdict.** (b) Use `syntax!` for the lossless tree, the formatter and the LSP's colouring. Hold it to `idyll tree --json` and `idyll fmt` with new differentials; that is byte-for-byte achievable for accepted programs. (a) **Keep `Parse.idl`** as the parser whose dump is held to chumsky. Replacing it is possible (front/ did it) but redoes finished work, and it gets harder once error text is compared.

### 2.2 `lang!` / `pass!` vs boot/'s IRs (Syntax, Hir, Core, Cut) and the pipeline

- **What they would replace.** `lang!` gives table-based IRs with automatic meta, and `pass!` writes only the changed cases.
- **Why parity survives.** The differentials compare hand-written *dumps* (`Dump.idl`, the `h::module` writer, Cut text), not data structures. Unique numbering is normalised by first appearance.
- **Where the risk is:**
  - in traversal *order* wherever it is observable: `fresh`/unique allocation, error order, `Report` order;
  - in the missing port features (`with set`, sorts with type parameters, passes rooted at a sort);
  - in the checker's NbE over Core-as-data, which front/ also kept hand-written;
  - in performance. Tables go through an effect (`CoreWriting`), and boot/ run time over the corpus is already long.
- **What front/ kept by hand even so:** the lowering's CPS core, the CEK machine, layout and the dumps.

**Verdict.** No parity obstacle in principle. But it would rewrite about 25k lines of finished, held passes (Rename, Scc, Elab and the rest, Lower, Cut) for no parity gain. Reserve `lang!`/`pass!` for **new** layers: a `Surface` if (a) above is ever chosen, tree-to-tree editor passes (rename edits, IR views for `idyll/ir`), and the REPL/tactic layer from front/.

The "pipeline" (`lang` in the sense of "the compiler as languages and passes") stays as boot/ has it.

### 2.3 `database!` vs incremental compilation

- **Rust has no salsa.**
  - `idyll-driver/src/incremental.rs` is *package-granular* fingerprint caching to disk: `.ipk` files with an 8-byte magic and a 64-bit fingerprint. The fingerprint covers the compiler binary, modules, `includeStr` digests, cfg, the unique slot and the dependencies' fingerprints. Parts have their own keys.
  - The LSP re-analyses a package after 150 ms of quiet.
- **`database!` is different.** It is an in-memory salsa-like memo (revalidation, early cutoff, cycles, threads), with `persisted` queries saved through a `Datum` codec.
- **Conflicts:**
  - The on-disk cache bytes and fingerprint hashing are Rust's (FNV and so on), not Lingua's codec.
  - Lingua's per-query granularity would change *what* is recompiled, and `tests/incremental.rs` pins package-level behaviour (`a_package_growing_does_not_recompile_the_packages_beside_it`).
- **What fits.** The incremental build is a `make!`/`Lingua.Make` concern ("again only when its sources or an interface it read changed"), not `database!`. `make!` has its own unit and manifest model and lock file, which would have to be made to reproduce the driver's exactly.

**Verdict.** Use `database!` for the **editor session** (LSP, REPL, agent), as front/'s `Session.mw` did. There is no Rust byte reference there except LSP answers (§2.4). For driver step 3's caches, port `incremental.rs` by hand, as Graph and Build were, or prove `make!` equivalent first. boot/ already agrees with the driver on 229 builds with hand code, and moving that onto `make!` would put the whole thing at risk again.

### 2.4 `lsp!` vs `idyll lsp` (`idyll-driver/src/lsp`, 2467 lines, `tests/lsp.rs`)

- **Shared ground.** front/'s `Server.mw` was an `lsp!`, and the Rust LSP (73ef40fd) followed it.
- **Concrete wire differences I found:**
  - **Position encoding.** Rust negotiates `positionEncoding` (`utf-8` if offered, otherwise UTF-16). Lingua always counts UTF-16.
  - **`textDocumentSync`.** Rust sends `save: {includeText:false}`; Lingua sends none.
  - **Completion.** Rust sends `triggerCharacters [".", ">", " "]`; Lingua's has no trigger characters.
  - **Extra capabilities.** Lingua always announces `foldingRangeProvider` and `selectionRangeProvider` with a `tree`. Rust announces `workspaceSymbolProvider`, `inlayHintProvider` and `codeLensProvider` as standard. Lingua has a `capabilities` feature and `requests`/`notifications` for extras.
  - **Scheduling.** Rust analyses after 150 ms of quiet. Lingua publishes after each edit, optionally threaded.
  - **Field order and number formatting.** JSON field order and numbers come from serde_json on one side and `Std.Json` on the other.
- **Byte parity on transcripts** needs one of: Lingua changes (encoding negotiation, configurable capability JSON, a debounce hook); a comparison of parsed JSON rather than bytes; or the Rust LSP moving to Lingua's choices.
- **The audit's `\r` line-index fix** has to land in Lingua's position conversion too (`Lingua.Lsp`).

**Verdict.** Usable, but `tests/lsp.rs` has no boot/ differential today. Define a semantic transcript differential (request in, parsed JSON out) rather than bytes, and propose the Lingua changes above.

### 2.5 `dap!` vs `idyll dap` (`idyll-driver/src/dap.rs`, 622 lines; `tests/dap.rs`, `tests/debug_info.rs`)

- **The architectures do not match.**
  - `idyll dap` is a **proxy**. It answers `initialize`, builds with debug info (`build_debuggable`), starts **`glade dap`**, replays the session, and then passes bytes both ways. The stepping machine and every answer after launch are Glade's.
  - `dap!` *owns* the protocol and asks the language for a steppable machine in Idyll (`launch`, `run` in slices, `frames`, …).
- **Today.** Wrapping a `glade dap` subprocess as a `dap!` "machine" would translate DAP into machine calls and back into DAP. Its answers (capabilities, event order, ids) would be Lingua's, not Glade's, so it would not reproduce `idyll dap`'s transcript.
- **Later.** `dap!` becomes the right tool once the debugger machine is Idyll: front/'s CEK machine (`Cek.mw`), or Glade written in Idyll, which is the stated bootstrap goal. At that point `glade dap` (Rust) would be what moves, or what is compared semantically.

**Verdict.** For driver step 3, port `dap.rs` as a hand proxy. It is small, and its byte contract is clear. `dap!` waits for an Idyll machine; that is a user decision about the Glade-in-Idyll order.

### 2.6 Others

- **`format!` vs `idyll fmt` (`idyllic-format`).** The Rust formatter *is* front/'s `format!` by hand, and front/ was held to it (`front_formats_every_program_as_the_same_program`). This is a good fit: hold boot/'s formatter to `idyll fmt` output byte for byte. boot/port/README already lists "a formatter in boot/" (CtorAttr, AttrLine, `@cfg` lines, the `with` nodes).
  - Note: Lingua's own CI skips `fmt --check` because `idyll fmt` mangles strings with holes and macro bodies. That matters if boot/'s sources contain macro calls.
- **`cli!` vs `main.rs` (clap).**
  - Help and usage text and error wording are clap's. Lingua's `Cli` prints its own, so byte parity on `--help` and errors is not achievable without the Rust side changing (dropping clap formatting) or the comparison excluding help.
  - Argument *semantics* are fine.
  - boot/'s `Main.idl` parses argv by hand today, and there is no CLI differential.
- **`repl!` vs `repl.rs` (861 lines).** Interactive terminal behaviour (LineEditor, Doodle panes) has no Rust byte reference except the tutorial sessions (entries → answers), which can be compared.
- **`mcp!`** (agent), plus front/'s tactic mode and course: **no Rust counterpart**. boot/ is the reference, so there is no parity conflict. This is the best first adopter of `database!`/`mcp!`.
- **`make!`/`Lingua.Resolve` vs driver step 3 (git, `update`, lock).**
  - Resolve claims the driver's lock format, but its hardening differs from `git.rs` and `tests/git_security.rs`. It has a scheme allowlist, `protocol.ext.allow=never` and `--end-of-options` on rev-parse. Whether it refuses a rev that is a path, or option-looking URLs, in every place `git.rs` does is unverified.
  - The audit's lockfile items apply (keys unescaped, tree never re-checked). Resolve writes `name = "${n}"` unescaped (`Resolve.idl:313`), so it **shares the escaping flaw**.
  - boot/'s `Lockfile.idl`/`Manifests.idl`/`Graph.idl` are already held to the driver. Port `git.rs` by hand, or audit Resolve to the same standard and differential first.

## 3. Dependency mechanics

### 3.1 Can boot/ use macros from a dependency today? No.

| Who builds boot/ | Sees `[dependencies]`? | Expands macros? |
|---|---|---|
| `idyllic boot/ -o …` (tests/boot.rs `boot()`) | **no**: `load_package` reads name, version and `src/` only | it expands a call only if the macro is in Std (no deps passed) |
| `idyll build` (Rust driver) | path and git, with lock | **yes** (reference interpreter) |
| boot/'s own driver (`IdyllBoot build`) | path: yes; git: `Beyond` | **no**: `Build.idl:179` makes any macro call or definition `Beyond` |

There is a further rule: MACROS.md v1 says a procedural macro "must come from a package the calling one depends on". So Lingua cannot be vendored *into* `boot/src` (as `IdyllBoot.Lingua.*`) and used as macros. Generated code's full paths (`Lingua.Query.…`) would not resolve there either.

### 3.2 Options

- **A. Vendored path-dependency packages.**
  - Copy pinned trees to, say, `boot/vendor/{Lingua,Scythe,Nettle,Pretty,Fuzzy,Doodle,LineEditor,Bloom,UnicodeWidth}`, each with its LICENSE and COPYRIGHT files. Rewrite their `Idyll.toml` dependencies to `path = "../X"`, keeping the dependency *name* `Anstyle` for Bloom. boot/'s manifest gets `Lingua = { path = "vendor/Lingua" }`.
  - This works with the Rust driver now. boot/'s own driver already reads path dependencies.
  - It needs Lingua's LICENSE first. That is a Lingua PR, Chris's decision; BSD-3 would match Fuzzy, Doodle and LineEditor.
  - Add a script to refresh the copies from pinned revisions, plus a CI check that they are unmodified.
  - Exclude `boot/vendor/` from `programs()`, or deliberately include it. Including it adds about 28k lines to every pass differential: more coverage, more test time, and new disagreements to settle.
- **B. Teach the harness to build boot/ with the driver.**
  - `compiler/idyllic` already dev-depends on `idyll-driver`. Replace `boot()`'s `idyllic <dir> -o` with `idyll::pipeline` building boot/ `--release` (Silo), which resolves path dependencies and runs macros.
  - Or give `idyllic` a `--dep NAME=DIR` option, but that duplicates the driver.
  - Git dependencies in `cargo test` would need network and a cache, so prefer A plus B.
- **C. `idyll build` by hand** (`cd boot && idyll build --release`), as the README's `idyll run` lines already do. Fine for people; the harness still needs B.
- **D. The generator route, as an interim.** Lingua's `scripts/generate.sh syntax|lingua|database` writes plain Idyll that is committed, so no macros run at build time. It still needs Lingua as a **package** (full paths), so it needs A and B anyway. It only removes the *expander* requirement for boot/ self-hosting. There is no generator for `lsp!`, `dap!`, `repl!`, `cli!`, `mcp!`, `format!` or `make!`; adding one would be a Lingua change.

### 3.3 Build time

- **Current cost.** boot/ is 36k lines, and a cold Silo build takes 12–19 minutes.
- **Added source.** Lingua and its dependencies add about 28k lines that are parsed and checked, since the package is the unit. Whole-program lowering drops what is never used, so Silo codegen only grows with what boot/ actually calls.
- **Macro expansion.** Each call costs a check, a link and a run on the tree-walking reference interpreter. MACROS.md plans an expansion cache, which is not built. A `syntax!` for Idyll's grammar of about 90 rules runs `Look`'s lookahead analysis at k ≤ 4 inside the interpreter. That could take minutes; it needs measuring.
- **Rough expectation.** Cold +50–90%, about 20–35 minutes, plus expansion. With the driver's incremental cache, dependency packages compile once per cache, but CI starts cold unless `target/` is cached.
- **Mitigations.** Use the generator route (D) for `syntax!`/`lang!`/`database!`, which takes expansion out of the build. Use Lingua `parts`. Build the dependencies once per CI run.

### 3.4 Self-hosting: do Lingua's macros run under boot/'s own compiler?

Not today. Self-hosting requires stage 1 to build boot/ into a stage 2 whose Cut is byte-identical. For that, boot/ needs:

1. **Path dependencies in builds.** It has these. Vendoring means no git fetch is needed for this.
2. **A macro expander matching `macros.rs`.** It has to:
   - find calls by the same rule (declaration vs expression position);
   - build the same `TokenTree` list, including `Laid` blocks;
   - check and link the small calling program;
   - **evaluate it**: by a port of `idyll-eval` (front/'s `Cek.mw` was held to `idyll-eval` "in the same number of steps", which matters for `FUEL`), or by lowering it to Cut and running it on Glade as a subprocess;
   - follow the same rounds for `lookup`, the same `fresh` numbering and the same depth limit;
   - render the expansion as text, lay it out and splice it with the same spans.

   The spans flow into debug info and diagnostics, so an `expand` dump differential is needed.
3. **Coverage of Lingua's own code.** boot/'s checker and lowering must cover all of Lingua and its dependencies' code: threads, STM, JSON, Process and Terminal natives. Add Lingua and its dependencies to the build differential (`boot_builds_as_the_driver_does` on a Lingua example, such as `examples/Calc` with path dependencies).

With the generator route (D), point 2 can wait: the committed generated code is ordinary Idyll. But boot/ still compiles Lingua's runtime (point 3).

## 4. Phased plan

**Constraints:**

- (a) The **audit hold**: no new boot/ stages until the audit's Rust fixes are mirrored, lexer and layout fixes included.
- (b) The **Scythe move**: the vendored generated lexer, after the audit's lexer fixes.
- (c) The **constructor-prefix rename** across boot/, in progress.
- (d) **Driver step 3** (`@export`, debug info, `idyll dap`, caches, git), then LSP and REPL.

### Phase 0: during the hold (no boot/ stage; proposals, docs, outside repos)

1. **Decisions** from Chris (§4 end): D1–D5.
2. **Lingua PRs** (repo `idyll-org/lingua`), as proposals:
   - **L1** LICENSE (BSD-3, Chris), plus COPYRIGHT naming Meadow Lingua's lineage. Blocks any vendoring.
   - **L2** `syntax!` `context` section (and fixed-text tokens) ported, or a documented hook where the fold kinds tokens.
   - **L3** generator option: a runtime module prefix, or emitting with `use` aliases instead of `Lingua.` full paths. This allows vendoring generated code without the Lingua package, as for Scythe.
   - **L4** generated parser: depth limit and fuel per the audit's "recursion depth limit" (mirror the Rust fix's limit and message).
   - **L5** `Lsp`: `positionEncoding` negotiation, line index honouring lone `\r` and form feed per the audit fix, `save`/`triggerCharacters` and full capability control, an optional debounce.
   - **L6** `Resolve`: lockfile escaping (audit), tree re-check, the `git_security.rs` cases. Or decide boot/ does not use Resolve.
   - **L7** prefixed constructors for generated enums (`CalcExprBin`), to fit (c), or confirm the module-isolation convention.
   - **L8** an expansion-cost measurement and the planned expansion cache (MACROS.md *Cost*), which is the Idyll repo's `macros.rs`.
3. **Scythe PRs**: the five already proposed in scythe-plan.md. Lingua's `lexer T` just needs `foldT`, so boot/'s hand fold or Scythe's fits either way.
4. **Idyll repo, preparation PRs (no boot/ stage):**
   - **I1** Harness: build boot/ through `idyll::pipeline` with path dependencies (option B), still with no dependencies, so behaviour is unchanged. Time it against `idyllic boot`.
   - **I2** Vendoring script and layout `boot/vendor/` (empty until L1). Exclude `boot/vendor` from `programs()`, or decide to include it.
   - **I3** New *Rust-only* dumps for later differentials: `idyll tree --json` already exists; a macro-expansion dump (`expand`: each call's rendered tokens and spans); a normalised LSP transcript runner over `tests/lsp.rs` cases.
   - **I4** Docs: boot/README and ROADMAP saying boot/ takes front/'s Lingua architecture for tooling, and which passes stay hand ports.

### Phase 1: after the hold (audit fixes mirrored; prefix rename landed or paused at a boundary)

5. **The Scythe lexer move** (scythe-plan.md steps 1–5). Add a trivia-keeping mode (Whitespace and Comment tokens) and a `foldToken` over lexer plus layout that yields virtual tokens. This is what `syntax!` will consume.

### Phase 2: the dependency path (first new stage)

6. Vendor Lingua and its 8 dependencies at pinned revisions (needs L1). Switch the harness to I1's driver build. Make sure every existing differential stays green, Cut byte for byte. Record the build-time delta.
7. **The macro expander in boot/**, held to `macros.rs` by the `expand` dump on the corpus programs that call macros (Std's `quote!`, pattern macros) plus Lingua's examples. Also remove the `Beyond` for macros in `Build.idl`. It needs an evaluator:
   - port `idyll-eval` (via front/'s `Cek.mw`); or
   - run on Glade.

   This is the self-hosting prerequisite and the biggest new piece.

### Phase 3: Lingua-shaped front for tools (parity targets exist)

8. **`syntax!` Idyll grammar:** port front/'s `Syntax.mw` to the Idyll Lingua, over the phase 1 fold. New differential: `boot_trees_as_the_driver_does` against `idyll tree --json` on every *accepted* program. Decide how refused ones are handled (D1).
9. **`format!` style:** front/'s, held to `idyll fmt` output on the corpus. This also closes the boot/port formatter checklist items.

### Phase 4: driver step 3, mostly hand ports

10. `@export`, debug info and the Cut cache: hand ports (no Lingua piece fits better).
11. `idyll dap`: a hand port of the proxy (`dap.rs`), held to `tests/dap.rs`-style transcripts. `dap!` is deferred to when an Idyll machine exists.
12. The incremental cache (`incremental.rs`) and git (`git.rs`, `update`): hand ports with the driver's formats. Use `make!`/`Resolve` only if L6 lands and a differential proves them equal.

### Phase 5: editor and agent layer on `database!` and friends

13. **`database!` session** (front/'s `Session.mw`) over boot/'s passes, plus **`lsp!` server** (front/'s `Server.mw`), held to `idyll lsp` by normalised transcripts. Needs L5, or the Rust side moving (D2).
14. **`mcp!` agent, tactic mode and course**: there is no Rust reference, so boot/ leads, as front/ did.
15. **`repl!` REPL**, held to the tutorial sessions' answers. **`cli!` command line**, with help text excluded from parity or the Rust side adopting it (D3).

### Phase 6 (optional, D4)

16. `lang!`/`pass!` for IRs, or a `Surface` replacing `Parse.idl`. Only if Chris wants the IRs in Lingua's form. Every step keeps the existing dumps green.

### Then

17. Self-hosting. With the phase 2 expander and the phase 6 decision settled, stage 2 builds boot/, Lingua included, to the same Cut.

**Order rationale:**

- The hold blocks stages, not proposals or harness plumbing. So L1–L8, the Scythe proposals and I1–I4 all fit in the hold.
- The Scythe move comes first because the `syntax!` front stands on its fold, and because it touches `Lex.idl`, which the audit fixes and the prefix rename also touch. Each of those lands separately.
- Phase 2 must precede any macro use.
- Phases 4 and 5 are independent and can interleave. Phase 4 has the clearer Rust contract.

**User decisions (Chris):**

- **D1. The parser.**
  - (i) Keep `Parse.idl` for the AST and use `syntax!` for the tree and tools. *Recommended.*
  - (ii) Replace it with `syntax!` plus a Surface `pass!`, as front/ did.
  - (iii) Move the Rust parser to a Lingua-shaped LL grammar, so both sides share one grammar. That needs the Rust side to move, and makes chumsky go.

  Also: on broken programs, whose tree and recovery is the reference?
- **D2. Tooling parity: bytes or meaning.** Does the Rust LSP, CLI or DAP move to Lingua's wire behaviour, or does Lingua move to Rust's, or do the differentials compare normalised JSON? Error *messages* in parsing: Lingua's or chumsky's when they are compared?
- **D3. `cli!` help text** vs clap's.
- **D4. IRs as `lang!`/`pass!`**: never, later, or now?
- **D5. How dependencies arrive:** vendored path packages (A) plus the driver harness (B), or the generator (D) to keep macros out of boot/'s build until the expander exists. Also whether vendored code joins the corpus.

## 5. Risks and open questions for Chris

1. **Licence.** Lingua has no LICENSE. Nothing can be vendored until Chris adds one; BSD-3 is suggested, matching his other packages. The MIT and Apache notices from Scythe, Nettle, Pretty, Bloom and UnicodeWidth must travel with the copies.
2. **Macro expansion cost on the reference interpreter is unmeasured.** A full Idyll `syntax!` could add minutes to every build, and Lingua's own MiniML bench already exhausts Glade's memory. Measure before committing. The expansion cache is planned but not built.
3. **Self-hosting grows a new mandatory piece.** boot/ has to evaluate Idyll at compile time, the same way and in the same steps, so that stage 2's Cut is identical. That is essentially porting `idyll-eval` (front/'s CEK machine is the head start).
4. **Two moving targets.** The Rust driver, `macros.rs` and Lingua (`branch = "main"`, moving daily) all change. Pin revisions, and make Lingua changes go through the same differential discipline as boot/. A Lingua bump could change generated code, and therefore Cut.
5. **The hand-held passes are the asset.** Replacing `Parse.idl`, Rename and the checker with Lingua forms buys no parity and risks months. The request ("syntax! and lang") may mean exactly that: confirm the scope.
6. **The editor tree on errors.** Lingua's resilient tree and `tree.rs`'s "Error node of the item's tokens" differ on broken input. Which is right for editors? Lingua's is better for editing; moving the Rust side is a `tree.rs` rewrite (the `idyll-tree/1` format).
7. **Security.** Lingua's `Resolve` and `Lsp` would need the audit's fixes too: lockfile escaping, the `\r` line index, recursion depth, git URL and rev hardening. An audit of Lingua (and of Scythe's generated code) should precede its use in the compiler.
8. **The corpus.** Should vendored packages and generated code join `programs()`? That adds about 28k lines per pass differential, which is good coverage at real test-time cost.
9. **The constructor-prefix rename.** Lingua-generated names (bare enum constructors, `newXY`, `linguaX_…`) will not follow boot/'s prefix convention unless L7 lands.
10. **DAP and the bootstrap order.** `dap!` only fits once a debugger machine is in Idyll. Is Glade-in-Idyll (or the CEK machine) the intended machine, and would `glade dap` then follow Lingua's protocol behaviour?
11. **Does `idyllic boot` stay?** If the harness builds through the driver, is the plain `idyllic <dir>` build of boot/ retired, or kept for a dependency-free boot/?

## Decisions (relayed 2026-12-24)
1. Keep Parse.idl for compiling; syntax! only for the lossless editor tree (fmt, tree, lsp).
2. Printed output byte-for-byte; LSP/MCP compared as parsed JSON; Rust is the reference except 3 and 6; Rust changes only where plainly wrong, own PR.
3. cli! help layout may differ; commands/flags/defaults/errors/exit 2 match clap.
4. IRs stay hand-written; revisit one at a time after pass! proves itself on the editor tree.
5. Lingua → BSD-3-Clause (add LICENSE first; none on main as of 07dd143). Vendor Lingua source + boot's own macro expander, not generated code. Vendored deps keep their licenses (Scythe MIT/Apache, Nettle+Pretty MIT, Fuzzy/Doodle/LineEditor BSD-3).
6. Broken programs: Lingua's tree wins; change Rust editor tree to match in own PR, bump JSON format past idyll-tree/1 (Mira reads it).
Order stands: audit hold → Scythe lexer → vendoring + expander → … Fix Lingua resolver's unescaped lockfile like the audit's.
