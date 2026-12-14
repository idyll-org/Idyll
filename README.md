# Hand-off, 2026-12-14: what the work on #67 and #68 still needs

This branch holds notes and programs only, and has no history in common with
`master`: read it, don't merge it.

**Neither #67 nor #68 is ready to merge, though CI is green on both.** Each was
being audited when the audits were stopped part way. They had already found five
blockers. The code they are in is the same on `claude/confident-pascal-n6o5o8`
(5c50c90e, the two merged together) as on the commits that were audited, so all
five are there too. They were reproduced on the audited commits, not on that
merge.

## Where things stand

| What | State |
|---|---|
| `master` | 39d7f437: #65 and #66 merged |
| #67, `soundness`, f63ba47e | CI green. Audited at 71b9bd97; the one commit since adds a line to `front/src/Driver.mw` |
| #68, `after-66`, 2bd49118 | CI green |
| `claude/confident-pascal-n6o5o8`, 5c50c90e | #68 merged into #67. Compared with an earlier trial merge of the two, whose `idyllic` tests passed (573): nothing is missing. Its choice of `effect_key` for `resumed_key` in `handlers.rs` is the better one |
| edge release | 4284294c: `master` with #65 and #66, and nothing of #67 or #68 |

## The blockers

Programs, trial patches and the auditors' own notes are in `audit-67/` and
`audit-68/` (README.txt in each).

### #67

**B1. Exponential time and memory**, in both compilers, new in #67. `heads.rs`
and `Heads.mw` move a `case` to the front of a function so that it can unfold in
types. In a function that starts with several `let`s, each a `case` with the
recursion in it, every one copies all that follows. With 8 constructors, 6
`let`s take 6.8 s in the Rust compiler and 7 take 59 s and 11 GB.
`MOST_PUT` counts the alternatives something is put into, and not those in what
is copied.
- Program: `E1.idl`; `mkE2.py N` and `mkE3.py` make larger ones.
- Fix: `patchB1.py`, Rust only. It works on every example there.

**B2. An ordinary instance is refused**, in both compilers; `master` takes it. A
method whose `case` is inside something (`"(" ++ (case t of ..) ++ ")"`,
`1 + (case s of ..)`), used by the instance of another type that also does
`map show xs`. In `trace.rs`, `begins` and `decides` say yes of a body that does
not start with a `case`. The method is then gone into from inside itself until
the steps are spent, and after that nothing is known of anything.
- Programs: `b2min.idl`, `B2_size.idl`.

**B3. The same, of a `case` on a pair**, in both compilers; `master` and 3af123e1
take it. `case (xs, ys) of { (a :: as, b :: bs) -> .. }` chooses whatever the
lists are, so it is gone into again and again.
- Programs: `B3_style.idl`, and t1 and t2 in `programs/x15.txt`.
- Fix tried for B2 and B3: `patchB2.py`, Rust only. A thing is gone into again
  from inside itself only if all of its case tree chooses. It puts both right,
  but refuses one program of the corpus, `#[a, b, c] == #[d, e, f]` (recursions,
  353). So something finer is wanted: steps counted for each thing gone into, for
  instance, and not for the node.

`trial-rust.patch` is all three on 71b9bd97, with some debug printing.

### #68

**B1. An `Int` is used as a `String`**, accepted by both compilers; `master`
refuses it. A match inside a `handle` says what an effect variable is, and the
effect is folded into that variable on the way out. The handler then sees `e`
and no `Exn`, and checks its clause at an argument nothing determines.
- Where: `effect_outside` in `matching.rs`, `effectOutside` in `Matching.mw`:
  the step that looks for a part of the row that is it inside, also when the
  `case` is the body of a `handle` (`Allowed.all` is false).
- Program: `B1-row-variable-handled-int-as-string.idl`.

**B1b. The same cause refuses a right program** that `master` answers with 100:
`B1b-same-cause-refused-master-answers-100.idl`.

No fix has been tried for either.

### Not blockers

- `F1` (#68): front/ takes `Exn (case b of ..)` for one effect whatever the
  `case` is. It is Strata's `effectKey`, on `master` too, and is being fixed in
  Strata.
- `L1` (#68): an effect-polymorphic call (`map'`) in an alternative that says
  what a variable of the row is, is refused, as on `master`.
- #68's second generator (`gen10.py`) had 9 programs marked NEWREFUSAL in its
  last two runs. Nobody has looked at them: they may be B1b, or wrong programs.
- Of #67's random instances (`gi.py`), 16 refused with seed 33 and 25 with seed 38
  ran on `master`. Nobody has sorted them into B2, B3 and the kinds the PR says
  are refused.

## What was not audited

- **#67:** packages and modules, and front/ on large random runs. Recursion
  through instances was only begun.
- **#68:** the caches (`typer::Found` and the one in `Lower.mw`) against a build
  without them (`nocache.patch` makes one), compile time and memory, coverage
  messages, and most of the hand-written programs.
- **The two together:** nothing. Termination (#67) reads the terms whose effects
  #68 changes.

## To finish

1. Fix the five in both compilers, with their programs in the corpora.
2. Have each fix, and the merged branch as a whole, audited afresh by someone who
   has not seen it. What holds a merge up: a proof of `Void`, a loop without
   `Div`, a value used at another type than its own, or anything worse than
   `master` (an ordinary program refused, a wrong answer, a crash, a check that
   doesn't end, a large slowdown), or the two compilers disagreeing. The rest can
   follow.
3. Merge #67 first, then #68.

A new file in `front/src` needs its line in `compilerSources` (`Driver.mw`).

## Choices that wait for the language's author

In `open-choices/`:
- **One effect at two types through a row variable** proves `Void`, on `master`
  too. The rule proposed: refuse it in the types, so that a function that handles
  an effect with a parameter names it in the row of what it is given. The other
  ways are a constraint on the row variable, and skipping to the right handler.
- **A once-only resumption that gets out in the handler's answer**: leave the stop
  at run time (proposed), or refuse it in the types.
- **Derived instances** are taken on trust by the termination check (proposed: so
  it stays).

## Meadow and Strata

`meadow/for-meadow.md` lists what was found there, with programs beside it. The
Meadow side has it all, and is working on:
- **the wrong answer** of a `@many` operation resumed twice through an inner
  handler (`repro.cut` prints 6016 for 6008): branch `multishot-inner-resume`;
- **Strata's unsound points**, its own version of the fixes: branch
  `strata-soundness`. When that is merged, raise the revision in
  `front/Meadow.toml`, with the matching changes in the Rust compiler
  (`second-line.patch`, `bug6-rust.patch`);
- **Linux builds that need glibc 2.39** and so don't start on Ubuntu 22.04.
  Idyll's `release.yml` needs the same change once theirs is known.

Until Meadow answers, `prim eq` of two descriptors, which `lower.rs` uses, is not
promised by Cut.

## Later

- Lessons 12 and 19 of the `:learn` course say things that #65 and #67 change.
- A mutable array can still be reached by two names through a `case`.
- `(1 + (case (1 + (case ..))))` takes front/ exponential time in checking.

## What is in the folders

- `audit-67`, `audit-68`: the two audits that were stopped. `programs/` has their
  hand-written ones, several to a file, and `generators/` the random ones.
- `audit-67-third`: the audit before, of 3af123e1. Its four blockers are fixed.
- `generators-67` (`fz5.py` to `fz9.py`, `ptf.py`; they need `p.py`) and
  `generators-68` (`gen9.py`, and in `lx/` `gen7.py`, `gen8.py` and a harness that
  runs programs through both compilers, both runtimes and the interpreter).

The scripts name folders of the machines they ran on (`/home/..`, `D:/..`), so
their paths need changing. Run random programs with a time limit and a memory
limit: some make the checker take all there is.
