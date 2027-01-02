# Instructions for agents

Before you write or change Idyll code (`.idl`) anywhere in this
repository, read [docs/STYLE.md](docs/STYLE.md) and follow it. `idyll fmt`
settles layout, but it never changes a token, so the rules in the guide's
section 2 (one `let` block instead of chained `let ... in let`, guards over
`if`/`case`, `use` for a path written more than once, unprefixed
constructors, upper-case codata destructors, PascalCase packages and their
directories, no name in a type that nothing uses, several traits as a list,
`(C a, D a) =>`, no `[]` grade a binder has anyway, `|>` for a chain of calls
on one value, `f = g >> h` for a small function that only pipes its argument)
are yours to keep. `idyll lint` finds some of what breaks them
([docs/LINT.md](docs/LINT.md)).

Before every push, run the formatter on what you changed and check the
repository the way CI does:

```sh
cd idyll-driver
cargo run --quiet -- fmt ../path/to/Changed.idl
cargo run --quiet -- fmt --check ..
cargo run --quiet -- lint --fix ../path/to/Changed.idl
cargo run --quiet -- lint --deny warnings ../lib ../examples ../bindings ../idyll-props ../bench
```

CI fails on any lint warning, as on any file `idyll fmt` would change.

(With an installed toolchain, `idyll fmt` and `idyll fmt --check .` from
the repository root do the same.)

When Chris decides a new style rule, add it to docs/STYLE.md with the date,
in the same PR as the code that follows it.

`IdyllBoot/` follows the guide too, but changes there belong to the bootstrap
work: tell that work about a rule rather than rewriting `IdyllBoot/` from
another task.

## Tests

[docs/TESTING.md](docs/TESTING.md) says what kind of test goes where. A bug
you fix gets a test of its exact program in the same PR, and a property if it
is one of a kind.

CI holds `idyll-props/` to what it was: a change to an error's words, to a
type as it is shown or to Std's public names fails a snapshot. If the change
is meant, write the snapshots again, read the difference, and commit it:

```sh
cd idyll-props
INSTA_UPDATE=always cargo test --release --test said --test tools
git diff tests/snapshots
```

If a property fails, it says the smallest program and how to run that case
again. Fix what it found; do not narrow the property to let it by.

## Releasing

A version is cut with `gh workflow run cut-release.yml -f version=X.Y.Z` on
the default branch, once a pull request that sets that version has merged.
It waits for `ci` to pass, makes the tag `vX.Y.Z`, and starts `release.yml`,
which publishes it (`.github/release/checks.sh` says what is checked). Do not
push a tag: sessions are refused, and the workflow is the way in. Start a
release only when Chris has said yes to that version, and ask him first for
the first version that is not an alpha.
