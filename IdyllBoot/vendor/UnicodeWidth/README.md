# UnicodeWidth

How many columns a character or a string takes up in a terminal, for
[Idyll](https://github.com/idyll-org/Idyll).

This is a port of Rust's [`unicode-width`](https://github.com/unicode-rs/unicode-width)
0.2.2, covering Unicode 17.0.0. It follows
[UAX #11](https://www.unicode.org/reports/tr11/) plus the crate's own rules for
the cases UAX #11 leaves open: emoji ZWJ sequences, flags, keycaps, variation
selectors, `\r\n`, Arabic lam-alef ligatures, and others.

## AI disclosure

UnicodeWidth is written with AI coding agents: Anthropic's Claude, through
Claude Code. Most of the code, the tests, the documentation and the commit
messages in this repository were written by an agent, under the direction of the
project's author, who decides the design and what goes in. Read it, and rely on
it, with that in mind.

## Install

In `Idyll.toml`:

```toml
[dependencies]
UnicodeWidth = { git = "https://github.com/idyll-org/UnicodeWidth", branch = "main" }
```

## Use

```idris
use UnicodeWidth (width, widthCjk, charWidth, charWidthCjk)

widths : (Int, Int, Int, Maybe Int, (Maybe Int, Maybe Int))
widths =
  ( width "hello",                       -- 5
    width "日本語",                       -- 6
    width "👨‍👩‍👧",                         -- 2: one emoji, five code points
    charWidth '\a',                      -- Nothing: a control character
    (charWidth '○', charWidthCjk '○')    -- (Just 1, Just 2)
  )
```

| function | type | |
|---|---|---|
| `width` | `String -> Int` | columns taken by a string |
| `widthCjk` | `String -> Int` | the same, with ambiguous-width characters counted as wide |
| `charWidth` | `Char -> Maybe Int` | columns taken by one character, or `Nothing` for a control character |
| `charWidthCjk` | `Char -> Maybe Int` | the same, with ambiguous-width characters counted as wide |
| `unicodeVersion` | `(Int, Int, Int)` | `(17, 0, 0)` |

Use the `Cjk` versions for East Asian text. Characters with
`East_Asian_Width=Ambiguous` (`○`, `§`, `→`, …) take two columns there and one
column everywhere else.

A string's width is not always the sum of its characters' widths, so for text
use `width` rather than adding up `charWidth`s. Inside a string, control
characters count as one column each, as in the crate.

These are the widths a terminal is *likely* to use. No standard requires
terminals to use them, and some don't.

## How it's made

- **`src/Tables.idl`** is generated from the crate's own lookup tables. The
  three-level trie is copied byte for byte, so looking up a character takes
  constant time. The data is stored as base-64 strings that are read in
  place and never unpacked.
- **`src/Machine.idl`** is a hand translation of the crate's `width_in_str`
  and `width_in_str_cjk`, arm for arm.
- **`src/Cases.idl`** is generated test data: every string in the crate's test
  suite, every sequence in `emoji-test.txt`, 6,000 random sequences of the
  characters the state machine treats specially, and the characters on each
  side of every width change. That comes to 10,799 strings and 2,260
  characters. The expected widths come from calling the crate itself, and
  `idyll test` checks that this port gives the same answer for every one.

To regenerate, or to move to a newer version of the crate, update the version
pin in `scripts/generate/Cargo.toml` and run:

```sh
scripts/generate.sh
```

This needs a Rust toolchain. The generator fingerprints the crate's state
machine and refuses to run if it changed, because then `src/Machine.idl` has
to be updated by hand first.

## Licence

Like the crate, this package is dual-licensed under [Apache-2.0](LICENSE-APACHE)
or [MIT](LICENSE-MIT), at your option. See [COPYRIGHT](COPYRIGHT).
