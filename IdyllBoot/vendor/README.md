# IdyllBoot/vendor/: Lingua and the packages it depends on

[Lingua](https://github.com/idyll-org/lingua), Idyll's framework for
language tooling (`syntax!`, `lang!`, `pass!`, `database!`, `lsp!`, ...),
and the eight packages it depends on, copied in: each a package of its
own, its git dependencies made path dependencies on the package beside it
(Doodle's `Anstyle` is Bloom), so that what IdyllBoot is to be built with
is in the repository and needs no network. IdyllBoot depends on them:
`IdyllBoot/Idyll.toml` names `Lingua` and `Scythe` as path dependencies,
and IdyllBoot's lexer machine (`src/LexMachine.idl`, which
`scripts/lexer.sh` writes with Scythe's generator from here) calls
Scythe's runtime, `Scythe.Scan`. No IdyllBoot module calls a Lingua
macro yet.

Each is its repository's tree at the commit pinned below, as
`scripts/vendor.sh` writes it, and nothing else is changed: `src/` and
every licence and notice file are as they are there. What is left out of
every one is its `Idyll.lock` (a path dependency is whatever is beside it,
which a lock does not pin), its CI (`.github/`), the scripts that write
its generated tables and test cases (`scripts/`) and its notes for agents
(`CLAUDE.md`); and of two, their examples and benchmarks, which are
packages of their own built against them. `scripts/vendor.sh` writes them
again from the pins, and `scripts/vendor.sh --check` says whether they are
what the pins make.

| Package | Repository | Commit | Licence | Left out besides the above |
| --- | --- | --- | --- | --- |
| `Lingua` | https://github.com/idyll-org/lingua | `927420eef53499a875eb6c0c55a514ce41504157` | BSD-3-Clause (`LICENSE`) | `examples/` (Calc, Session, Tool, Format, Build, MiniML) |
| `Scythe` | https://github.com/idyll-org/Scythe | `175d53967d67ea020cf9efa570aaff4d6edad8a1` | MIT or Apache-2.0, a port of logos (`COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE`) | `Bench/`, `Example/` |
| `Nettle` | https://github.com/idyll-org/Nettle | `272da4f307eb79c8d2bb234c7b4d06663850593d` | MIT, a port of ariadne, painting as yansi does (`COPYRIGHT`, `LICENSE`, `LICENSE-yansi`) | |
| `Pretty` | https://github.com/idyll-org/Pretty | `465734a4e5686ec168944f36a40f077e914af177` | MIT, a port of pretty.rs (`COPYRIGHT`, `LICENSE`) | |
| `Fuzzy` | https://github.com/idyll-org/Fuzzy | `23c348848f7965bf0a3e138661a18e01c58ec1e0` | BSD-3-Clause (`LICENSE`) | |
| `Doodle` | https://github.com/idyll-org/Doodle | `657f50d2d78279c78daa341d03dc4ff35d18418e` | BSD-3-Clause (`LICENSE`) | |
| `LineEditor` | https://github.com/idyll-org/LineEditor | `f919a36ffcba6bfe576c14b2cf98884cd1d29fd7` | BSD-3-Clause (`LICENSE`) | |
| `Bloom` | https://github.com/idyll-org/Bloom | `6fb82030359db0a0ff4ca07507cc33d4115b94e4` | MIT or Apache-2.0, a port of anstyle (`COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE`) | |
| `UnicodeWidth` | https://github.com/idyll-org/UnicodeWidth | `6b04372b1ef331d92f87798b806895e34245e950` | MIT or Apache-2.0, a port of unicode-width; its width data is Copyright Unicode, Inc., under the Unicode License (`COPYRIGHT`, `LICENSE-MIT`, `LICENSE-APACHE`) | |

Scythe is pinned at the commit IdyllBoot's lexer machine was made by
(`scripts/lexer.sh`); the rest at their repositories' heads when they were
vendored, which are newer than Lingua's own `Idyll.lock` names (at those,
seven of the eight are not set out as `idyll fmt` sets them out, which CI
asks of every `.idl` file here). Lingua builds and runs against these.

How they are held:

- `compiler/idyllic/tests/boot.rs` builds IdyllBoot as the driver does,
  these with it, for every test there (and CI's `scripts/boot-tests.sh
  build` the same way); its driver passes (`manifest`, `resolve`,
  `workspace`) read IdyllBoot's manifest, and every one here, as they read
  every package of the repository.
- `compiler/idyllic/tests/boot.rs`'s
  `boot_builds_with_lingua_as_the_driver_does` builds a small program
  that uses `syntax!` (`compiler/idyllic/tests/lingua/TinySyntax/`) with
  Lingua from here, by IdyllBoot and by the Rust driver, and holds what
  its macros expand to, its Cut and what it prints run on Glade to the
  driver's.
- CI's `idyll fmt --check ..` and `idyll lint --deny warnings ../IdyllBoot`
  cover them, as they cover IdyllBoot, and so does
  `idyll-driver/tests/tree.rs`, which reads every `.idl` file here.
- The harness's per-file passes (`programs()`, and `settled.rs`'s
  formatter run over IdyllBoot) leave them out: they are not IdyllBoot's
  modules, and would read some 7.6 MB more in every pass (Nettle's
  `src/Cases.idl` alone is 4.3 MB of test cases).

To move a pin: change it in `scripts/vendor.sh` and here, run
`scripts/vendor.sh`, and check that the above still passes.
