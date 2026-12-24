# Guard rewrite tools (not for merging)

Scripts the guards sweep used, on a branch so sessions without the project
folder can fetch them.

- `guards.py [--write] [--report] FILE...`: equations whose whole body is an
  if chain (or a `case` on True/False) become guards. `--alts`: a case
  alternative whose whole body is an else-if chain (2+ ifs) takes
  alternative guards. `--lets`: a whole body `let .. in if .. else if ..`
  (2+ ifs) becomes guards with the let's lines in a `where` (needs #207).
  Uses `idyll tree --json`; run `idyll fmt` twice on changed files after.
- `keep-all-probe.patch` (compiler/* hunks only): `IDYLL_KEEP_ALL=1` keeps
  every top-level definition as a root, so `cutof.sh PKG OUT` prints the
  Cut of all of them; `cutcmp.py BEFORE.raw AFTER.raw` compares definition
  by definition (local names renumbered), `cutcmp2.py` folds
  `<x | μ̃ v: bool. prim if(v; ..)>` into `prim if(x; ..)`.
