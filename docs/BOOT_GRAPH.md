# What IdyllBoot/ needs for `Std.Collections.Graph`, and could use it for

(For the port only: this file goes before the branch merges.)

`lib/Std/src/Collections/Graph.idl` is new: persistent directed graphs, whose
vertices are the integers `0` to `size - 1`. Nothing else in Std changes, and
the module uses nothing IdyllBoot/ does not read already: it checks Std with
this module in it as the Rust compiler does (`boot_checks_std_as_a_package_*`,
in the trial below).

## What it needs

`src/StdSources.idl`: the new module, where `MODULES` in
`idyllic/src/stdlib.rs` has it, after `Collections.Array`:

```idris
    ("Collections.Graph", includeStr "../../lib/Std/src/Collections/Graph.idl") ::
```

(And `README.md` counts Std's modules: they are one more, 77.)

## What it could use it for

Tarjan's algorithm is written out three times, each over `Map Int` cells:
`tarjan` in `Parts.idl` and `Scc.idl`, and `stronglyConnected` in
`Positivity.idl` (which `Termination.idl` and `Elab.idl` use too). All three
are `G.stronglyConnected`, which promises what they rely on:

- it searches from vertex 0 up, and looks at a vertex's successors in the
  order they were given;
- each component comes after every other it leads to, in the order Tarjan's
  algorithm finds them, which that search settles;
- a component's vertices are in the order they were met, the first met first.

That is `Positivity.idl`'s order to the vertex. `Parts.idl` and `Scc.idl` give
each component in the order it is popped, which is the reverse. `Parts.idl`
does not look at that order, but `Scc.idl`'s `emit` goes through a component's
members in it to decide what else comes early, so reverse each there.

```idris
use Std.Collections.Graph as G

-- Positivity.idl, and Parts.idl the same
stronglyConnected : Map Int (List Int) -> Int -> List (List Int) ! Div
stronglyConnected edges n = G.stronglyConnected (G.fromList (entries edges 0 n))

entries : Map Int (List Int) -> Int -> Int -> List ((), List Int) ! Div
entries edges v n
  | v >= n = Nil
  | otherwise = ((), M.getOr Nil v edges) :: entries edges (v + 1) n

-- Scc.idl
tarjan n edges = mapL (\c -> reverseL c) (G.stronglyConnected ..)
```

This was tried in a copy of IdyllBoot/ at master `da19358b`, with all three
replaced so (180 lines fewer). Built with Silo, it passes nine of
`compiler/idyllic/tests/boot.rs`'s tests: those that order bindings and types
(`boot_orders_*`, `boot_renames_and_orders_*`), `boot_checks_as_*`,
`boot_checks_the_corners_*`, `boot_checks_programs_with_std_*`,
`boot_checks_std_as_a_package_*`, `boot_lowers_the_corners_*` and
`boot_builds_*`. The others were not run.

It is also quicker: on 20,000 vertices and 60,000 edges, `Positivity.idl`'s
takes 530 ms on Silo and this 15, and it may be as deep as it is large.

Others that fit, each a choice:

- `reaching` in `Parts.idl` (what leads to the root) is
  `G.reachable #[0] (G.transpose g)`, in one pass rather than one for each
  step of the longest way.
- `orderDatas` in `Scc.idl` is `G.postorder (G.vertices g) g`.
- `earlyFirst` in `Scc.idl` is a `G.postorder` too, over the graph of the
  components with each one's edges in the order `emit` finds them, from the
  components of `firsts` and then every component. (Not `G.condense`'s graph,
  whose edges are smallest first.)
- `kahn` in `Scc.idl` is `G.topSort`, which takes the least vertex that is
  ready, if the vertices are numbered by place; but where there is a cycle
  `topSort` answers the cycle, and `kahn` goes on, so it needs `condense`
  first or stays as it is.
