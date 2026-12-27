# IdyllBoot and arrays without a space before `]`

On 2026-12-26 Chris decided that an array literal's last `;` is closed up to
its `]`: `#[;]` and `#[x;]`, not `#[; ]` and `#[x; ]`. `idyll fmt` (the
Rust formatter, `compiler/idyllic-format`) now writes them that way.

What IdyllBoot needs: nothing today.

- No `.idl` file under `IdyllBoot/` writes an array as `#[x; ]` or `#[; ]`
  (checked on master at 37b42b3), so `idyll fmt --check IdyllBoot` is
  clean with the new rule.
- IdyllBoot has no formatter of its own yet. When it gets one (the port of
  `idyll fmt`), its rule for a separator in `#[...]` should put the space
  only before an element, as `Kind::SeqRest` does in
  `compiler/idyllic-format/src/style.rs`, so that a last `;` with nothing
  after it is followed directly by `]`.
- The parser side needs no change: `#[;]` and `#[x;]` already parse in both
  the Rust parser and IdyllBoot's (`IdyllBoot/src/Parse.idl`, the sequence
  and array reader, says `#[;]` is the empty array), and `#[; ]` still
  parses in both.
