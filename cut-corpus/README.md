# Cut corpus

Every program of three of Idyll's test corpora (`handwritten`, `exhaustive`
and `tutorial`, in `compiler/idyllic/tests/corpus/`) and of its tutorial's
REPL sessions that type checks and runs to an answer, as the Cut it is
lowered to (`docs/CUT.md` in the Glade repository), with what running it
gives: the corpus that Idyll's runtimes, Glade and Silo, check themselves
against. It is step 4 of the back-end plan in `ROADMAP.md`.

- `pure/`: no effects.
- `world/`: only the runtime's own effects, which the Cut's native table
  binds.
- `handlers/`: handlers of the program's own (`handle` and `perform`).

Each program is two files:

- `NAME.cut`, the Cut and nothing else: exactly what the lowering prints.
- `NAME.expect`, which has:
  - the Idyll source (`-- |` lines);
  - a `prints:` line for each line the program prints;
  - `unterminated`, if no newline ends the last line it prints (it wrote
    with `putStr`), when the answer follows that line's text directly;
  - `answer:` with its answer as the REPL writes it, which the Cut computes
    and prints as its `answer str` (absent for `answer none`);
  - `exit:` with its exit status;
  - `nondeterministic`, if it uses random numbers or the clock, when what
    it prints cannot be expected again and only its exit status is checked.

So a program's whole standard output is its `prints:` lines, each followed
by a newline but the last if `unterminated` is there, then its `answer:`
text with no newline after it; and its exit status is `exit:`. That is what
`glade run` gives, and what `silo run`'s output ends with (its build may
write lines of its own first).

The answers are the reference interpreter's, Idyll's specification
(`idyll-eval/`), so that no runtime is checked against itself.

A program that does not lower is listed in `not-lowered.txt`, with why:
today those of the type families' corpus that the compiler refuses, each of
which says so in its first line (`-- refused`).

Generated; don't edit by hand. CI writes it again before it runs it, so
Glade and Silo are held to the Cut the compiler writes today; what is
checked in is the copy Glade's repository takes (its `scripts/corpus.sh`),
as it was when it was last written, and may have fewer programs. The back
end's reference machines run the same programs, compiled afresh, in
`idyll-eval/tests/machines.rs`. To regenerate, from `idyll-eval/`:

```sh
cargo run --release --example cut_corpus -- ../cut-corpus
```

To run every program on a runtime, as many at once as there are cores, and
hold it to its `.expect` (CI does, on both), from the repository's root with
`glade` and `silo` on the path (or `IDYLL_GLADE` and `IDYLL_SILO` naming
them):

```sh
python3 scripts/cut-corpus.py cut-corpus glade
python3 scripts/cut-corpus.py cut-corpus silo
```
