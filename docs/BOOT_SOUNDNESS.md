# For the bootstrap compiler: the checker fixes before 0.1.0

Two changes in the Rust compiler that need the same in `boot/` (`IdyllBoot/`
once PR 248 is in). Not to be merged: this branch only carries the list.

## 1. Idyll.toml mistakes (PR 255, branch `manifest-errors`)

`boot_reads_manifests_as_the_driver_does`, `boot_reads_versions_..`,
`boot_resolves_packages_..` and `boot_builds_..` differ until then. The rules
are in `idyll-driver/src/package.rs`, `semver.rs`, `git.rs` and
`workspace.rs`; the cases in `idyll-driver/tests/manifest_errors.rs`.

- Every problem and warning starts with where it is: `line 4: ..`.
- A line that is no `[section]` and no `key = value` is an error, and so are
  a header with no `]`, an unclosed `[` or a `]` that closes nothing in a
  value, and a value that is not one quoted string where one is wanted
  (`write `name = "Eq"``).
- An unknown section or key is a warning, with `did you mean ..?` where one
  is near.
- A dependency that names no source is an error. One that names two of
  `branch`, `tag`, `rev` and `version` is an error and not a warning.
- A package name's rule is said as the rule: "so it starts with a capital
  letter, and has only letters and digits after it", where no name can be
  suggested.
- `req 1: 1.0.0` where it was `none` (`semver.rs`).

## 2. The type checker (branch `soundness-holes`)

Each has its programs in `compiler/idyllic/tests/`, `soundness.rs`,
`soundness_ends.rs`, `soundness_nested.rs`, and `std.rs`.

### An effect that names what is bound inside (`soundness.rs`)

- `leave_effects`, `check_left` and `told_by` in `elab.rs`, called on leaving
  a `case` alternative, each split and `with` of a match (three places in
  `matching.rs`), a handler's `return` and operation clauses, and `let` and
  `let [x]`, inferred and checked.
- `Wanted::Left {part, effects, outer}` in `handlers.rs`, looked at again
  when the definition is closed.
- The error `EffectEscapes`, its part "an alternative of this", "this
  clause" or "this".
- `unbox` binds an opaque variable where the box's computation has effects;
  `leave_type` for an inferred `let [x]`.
- `prune_to` tests the kept variables' types at the whole context's level.
- A handler whose body's row has an error already takes error arguments.

### Instances that do not end, and calls thrown away (`soundness_ends.rs`)

- The parser takes `@terminating` on an instance, and gives a `judged` list
  beside `terminating` (which is as it was, so dumps of it match). A derive
  clears it, the renamer carries it, and the checker uses `terminating` less
  `judged`.
- Elaboration notes the uses of hints and reorders, notes the parts whose
  type says `! Div`, and passes what an instance looks like to closing; the
  error `InstanceMayNotTerminate`.
- Evaluation while a group is judged keeps what a `let` binds, a function is
  given or a `case` takes apart, if running it may call the group (`FIRST`),
  and gives a recursion inside another definition what is around it
  (`AROUND`): `judging.rs`.
- Termination: `settled`, `made_of_pieces`, `terminates` for each loop and
  the nodes judged, and `follow` (`follow.rs`) where the group is not seen to
  end by itself. A group only seen to end that way stays opaque. How many
  nodes it may have grows with the group (`most_nodes`, `most_of_one`).
- Closing drops the edges to and from what is vouched for, and then follows.
- After #277: a transparent definition unfolded while a group is judged
  keeps what it is given, `keptFirst` of each argument in its spine (the
  first outermost) around what it unfolds to, as an equation chosen by a
  match may throw one away: `unfold` in `termination.rs`, branch
  `thrown-by-match`. The test is `a_call_thrown_away_by_a_match_is_a_call`.

### A recursion inside another, known by what is around it (`soundness_nested.rs`)

- A reference to a recursive definition inside another is applied to the
  variables around it: `around.rs`. The context's entry for a constant
  carries them, `declare_opaque` takes them, looking one up applies it to
  them; the checker gains `around`, `families` and `inner`.
- `declare_recursive` for a local group, and then `known_by`, which leaves
  only what the group goes by. It is applied to them if any is unknown to the
  types, bound or the value of a computation; and a group with such around it,
  past the top level (`is_inside`), does not unfold.
- `sort_of`, `row_is_many` and `effect_key` ask `constant_at`.
- Positivity: `mentions` and `written` go by `made_of`, so a type hidden in a
  recursion in a constructor's type is seen.
- Termination and closing take the group's own around arguments off after
  zonking (`without_around_of`). While a group is judged, evaluation takes
  those of every other definition off, and gives it `AROUND` in their place
  (`given_around`, `eval_apps`).
- A compiled package exports `around` and `families`; its code, definitions
  and types are exported without them, and `with_around` puts something in
  their place where the termination check reads another package's.
- What the checker gives back has none, and errors show a definition as it is
  written (`show_as_written`).

### A handler that resumes its own operation twice (`std.rs`)

- `held_in` in `linear.rs`: what a function's body uses of what is around it
  is held while its effects run (called in `close_effects`, and where a
  lambda is inferred), as its own parameter is.
- `handlers.rs`, at the end of `handle`: where a clause uses its resumption
  more than once, the same of what the body and the `return` clause use, with
  the handled effect. One of a linear type is `LinearAcrossMany`.
