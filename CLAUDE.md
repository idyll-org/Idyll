# Instructions for agents

Before you write or change Idyll code (`.idl`) anywhere in this
repository, read [docs/STYLE.md](docs/STYLE.md) and follow it. `idyll fmt`
settles layout, but it never changes a token, so the rules in the guide's
section 2 (one `let` block instead of chained `let ... in let`, guards over
`if`/`case`, `use` for a path written more than once, unprefixed
constructors, upper-case codata destructors) are yours to keep.

Before every push, run the formatter on what you changed and check the
repository the way CI does:

```sh
cd idyll-driver
cargo run --quiet -- fmt ../path/to/changed.idl
cargo run --quiet -- fmt --check ..
```

(With an installed toolchain, `idyll fmt` and `idyll fmt --check .` from
the repository root do the same.)

When Chris decides a new style rule, add it to docs/STYLE.md with the date,
in the same PR as the code that follows it.

`boot/` follows the guide too, but changes there belong to the bootstrap
work: tell that work about a rule rather than rewriting `boot/` from
another task.
