# Testing

What each kind of test is for, and where one goes.

| | where | what it is for |
|---|---|---|
| examples | the crate's own `tests/`, and `compiler/idyllic/tests/` | one program, and exactly what is said of it |
| the corpora | `compiler/idyllic/tests/corpus/*.txt` | programs every engine is run on: `IdyllBoot/`, the reference interpreter, Glade, Silo, the back end's machines (`exhaustive.txt` is of layouts, and only read) |
| properties | `idyll-props/tests/` | what holds of every program: made up, or changed at random |
| Std against models | `idyll-props/StdProperties/` | that the standard library does what a plain list, or arithmetic, says it should: `@test`s in Idyll |
| snapshots | `idyll-props/tests/snapshots/` | what the compiler says, whole, so that a change to it is seen in review |
| known bugs | in `idyll-props/tests/`, or `idyll-driver/` for what only it can reach, `#[ignore = "known bug: .."]` | a bug found and not fixed yet |

**A bug that is fixed gets a test of its exact program**, in the pull
request that fixes it. If the bug is one of a kind (a rule broken in one
place that could be broken in others), it gets a property too, or its
program goes in a corpus, where every property starts from it.

## Properties

```sh
cd idyll-props
cargo test --release              # what a pull request runs
cargo test --release --test front # one file of them; `programs` needs glade and silo on the PATH
```

A property is a function from a program to `Ok(())` or what is wrong. The
helpers in `idyll-props/src/check.rs` run it: `holds_of_text` on programs of
the corpora with a few tokens and lines changed, `each` on every program as
it is, `holds` on values any [proptest] strategy makes.

`idyll-props/src/generate.rs` makes up well-typed programs, for what holds
only of those: `tests/programs/` runs them on the reference interpreter, as
Cut, on Glade and on Silo, which are to come to one answer. What they are
made of is what the back end has got wrong before, and
`tests/programs/made_of.rs` asks that enough of them have each thing in them;
a bug in something new wants that thing in the generator. What they go
without, as it is a known bug, is said where they do, with the bug's test:
once it is fixed, let them have it. Some bugs are met in too many ways for that:
`idyll-props/src/known.rs` tells a failure that is one of them, which is counted
and not failed on, unless there are more than a few.

`tests/verdicts/` holds the checker to one verdict however a program is
written: put in a `let`, a `case` or a local function, called through
another, renamed, in another order, in two modules or two packages. The
programs of `refused.txt` stay refused, and those of the corpora, of
`accepted.txt` and made up keep their types and their answer. **A hole in the
checker that is closed gets its program in `refused.txt`**: the first line
names it and the kinds of error it has. What a change may not be made to, as
the verdict may then be another, is said where `edit.rs` leaves it out.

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
the fix; until there is one, make it a known bug. It also runs those of
`IdyllBoot/`'s comparisons that take too long for a pull request, the `night`
of `scripts/boot-tests.sh`.

### Properties of the standard library

Those are written in Idyll, with `Std.Test.Property`, as the package
`idyll-props/StdProperties/`: a module for each part of Std, which holds it to
a plain model of it (a vector to a list, a map to a sorted list of pairs) or
to the laws it should keep. `idyll-props/tests/std.rs` runs them all on Glade,
and on Silo those about numbers and text; at night, Silo runs them all too.
One of them alone is quicker with an `idyll` at hand:

```sh
idyll test --path idyll-props/StdProperties Maps.mapIsSortedPairs
```

A generator that never makes what a property is about holds it to nothing:
`Reach.idl` counts how often each makes the values that matter, so give a new
one a line there.

[proptest]: https://proptest-rs.github.io/proptest/

## Snapshots

A snapshot is a file with what the compiler said last time ([insta]). CI
never writes one: a test fails if what is said has changed, with the
difference. When the change is meant, write them again and commit them, so
that the pull request shows it:

```sh
cd idyll-props
INSTA_UPDATE=always cargo test --release --test said --test tools
git diff tests/snapshots
```

| | what is in it |
|---|---|
| `corpus-*` | each program of the corpora, and its types, or what is wrong with it and where |
| `check-*`, `read-*` | the smallest program for each error there is, drawn as a person sees it |
| `std` | the prelude's and Std's public names, each with its type |
| `tools/*` | what `idyll init`, `tree`, `names` and the editor's completion give, and a lock |

The help of each command is `idyll-driver/tests/snapshots/`'s, as only that
workspace builds the command: `INSTA_UPDATE=always cargo test --test help` there.

A new error needs a program: `tests/said/check.rs` does not compile without
one for a new kind of the type checker's, and a message no program is told
fails `every_message_of_..`. A snapshot no test writes any more fails too.

[insta]: https://insta.rs/

## Known bugs

A test named `known_bug_..`, with `#[ignore = "known bug: .."]`, says what
should happen and does not yet. It is not run on pull requests. The nightly
run does run them (idyll-props' and idyll-driver's), and names those that pass now, whose `#[ignore]` can go.

```sh
cargo test --release -- --ignored known_bug
```
