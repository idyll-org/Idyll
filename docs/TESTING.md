# Testing

What each kind of test is for, and where one goes.

| | where | what it is for |
|---|---|---|
| examples | the crate's own `tests/`, and `compiler/idyllic/tests/` | one program, and exactly what is said of it |
| the corpora | `compiler/idyllic/tests/corpus/*.txt` | programs every engine is run on: `boot/`, the reference interpreter, Glade, Silo, the back end's machines |
| properties | `idyll-props/tests/` | what holds of every program: made up, or changed at random |
| known bugs | beside the tests of what they are in, `#[ignore = "known bug: .."]` | a bug found and not fixed yet |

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
command that runs that case again:

```
on this, made smaller:
--------
let x  = 1
    in x
--------
run it again, in idyll-props/:
  PROPTEST_RNG_SEED=1 cargo test --release setting_a_changed_program_out_keeps_it
```

Each night `.github/workflows/properties.yml` runs twenty times as many
cases, from a seed of its own. Put what it finds in a corpus or a test, with
the fix; until there is one, make it a known bug.

[proptest]: https://proptest-rs.github.io/proptest/

## Known bugs

A test named `known_bug_..`, with `#[ignore = "known bug: .."]`, says what
should happen and does not yet. It is not run on pull requests. The nightly
run does run them, and names those that pass now, whose `#[ignore]` can go.

```sh
cargo test --release -- --ignored known_bug
```
