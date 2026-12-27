# IdyllBoot and the linter

On 2026-12-27 Chris asked that CI fail on lint warnings, so that nothing the
linter finds merges. CI now runs `idyll lint --deny warnings` over all of this
repository's Idyll code except `IdyllBoot/`, which belongs to the bootstrap work.

What `idyll lint IdyllBoot` finds on master at the time of writing:

| Rule | Warnings | Hints |
|---|---|---|
| `unused-binder` | 11,740 | |
| `let-chain` | 1,027 | |
| `guards` | 148 | 1,231 |
| `pipe` | 41 | 10 |

What IdyllBoot needs, for CI to cover it too:

1. Run `idyll lint --fix IdyllBoot` (repeat it until nothing changes: a fix
   that overlaps another waits for the next run), then `idyll fmt IdyllBoot`.
   Every fix it makes is safe, shown to give the same program, and kept only
   if the package still checks.
2. Fix by hand, or `@allow("rule")` with a reason, whatever has no safe fix.
3. Add `../IdyllBoot` to the `lint --deny warnings` step in
   `.github/workflows/ci.yml`.
