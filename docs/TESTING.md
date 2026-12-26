# Testing

What each kind of test is for, and where one goes.

| | where | what it is for |
|---|---|---|
| examples | the crate's own `tests/`, and `compiler/idyllic/tests/` | one program, and exactly what is said of it |
| the corpora | `compiler/idyllic/tests/corpus/*.txt` | programs every engine is run on: `IdyllBoot/`, the reference interpreter, Glade, Silo, the back end's machines (`exhaustive.txt` is of layouts, and only read) |
| properties | `idyll-props/tests/` | what holds of every program: made up, or changed at random |
| known bugs | in `idyll-props/tests/`, or `idyll-driver/` for what only it can reach, `#[ignore = "known bug: .."]` | a bug found and not fixed yet |

**A bug that is fixed gets a test of its exact program**, in the pull
request that fixes it. If the bug is one of a kind (a rule broken in one
place that could be broken in others), it gets a property too, or its
program goes in a corpus, where every property starts from it.

## Properties

```sh
cd idyll-props
cargo test --release              # what a pull request runs
cargo test --release --test front # one file of them
```

A property is a function from a program to `Ok(())` or what is wrong. The
helpers in `idyll-props/src/check.rs` run it: `holds_of_text` on programs of
the corpora with a few tokens and lines changed, `each` on every program as
it is, `holds` on values any [proptest] strategy makes.

The same cases are run every time, so that a pull request never fails, or
passes, by luck. A failure says the smallest program it found, and the
command that runs that case again. (A program is picked by its name, so one
added to a corpus changes only the cases it takes itself.)

```
on this, made smaller:
--------
let x  = 1
    in x
--------
run it again, in idyll-props/:
  PROPTEST_RNG_SEED=1 cargo test --release setting_a_changed_program_out_keeps_it -- --include-ignored
```

A property counts what it really looked at (`Looked`) and fails if that is
fewer than it should be, so that it cannot pass by finding nothing to check.

Each night `.github/workflows/properties.yml` runs twenty times as many
cases, from a seed of its own. Put what it finds in a corpus or a test, with
the fix; until there is one, make it a known bug.

[proptest]: https://proptest-rs.github.io/proptest/

## Known bugs

A test named `known_bug_..`, with `#[ignore = "known bug: .."]`, says what
should happen and does not yet. It is not run on pull requests. The nightly
run does run them (idyll-props' and idyll-driver's), and names those that pass now, whose `#[ignore]` can go.

```sh
cargo test --release -- --ignored known_bug
```
