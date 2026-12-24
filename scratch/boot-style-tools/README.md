# boot/ style tools (scratch branch, not for merging)

For the bootstrap session, which owns boot/. Chris asked (2026-12-24) to send it both boot/ lists.

let/ — join chained `let .. in let .. in` into one layout let.
- boot-dry-run.txt: every MERGE/KEEP by file:line on master 126e05bb (956 chains, 2,464 joins, 5 kept for capture).
- letchain.py FILE... [--write]: works on `idyll tree --json`; joins only when the later let binds no name the earlier lines bind or mention (a let's lines are one recursive group), never across a `[x] = e` line (the parser takes it only as a block's single line); comments between lets move into the block. Run `idyll fmt` after.
- Check: build a probe compiler with keep-all-probe-compiler-only.patch (IDYLL_KEEP_ALL keeps every top-level def as a root), then cutof.sh before/after and cutcmp.py def by def.

guards/ — the guards sweep's boot/ candidates (boot-candidates.txt, 688) and its tools (guards.py, cutcmp.py, cutof.sh, norm.py). Paths inside the scripts point at the agents' own machines; adjust them.
