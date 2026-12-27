#!/bin/sh
# Write IdyllBoot's lexer machine again: src/LexMachine.idl, from the token
# declaration lex/Token.scythe, by Scythe's generator at the commit pinned
# here (https://github.com/idyll-org/scythe).
#
#   IdyllBoot/scripts/lexer.sh           write src/LexMachine.idl
#   IdyllBoot/scripts/lexer.sh --check   write it aside, and fail if it is
#                                        not what is checked in
#
# It needs `idyll` (or IDYLL naming one), git and the network, to fetch
# Scythe; SCYTHE names a checkout of it to use instead, which is moved to
# the pinned commit if it is not there. `cargo test` does not run this: the
# tests cannot reach Scythe. Run it whenever the declaration changes, or
# when the pin is moved (and update IdyllBoot/README.md's pin with it).

set -eu

SCYTHE_REPO=https://github.com/idyll-org/scythe
SCYTHE_REV=175d53967d67ea020cf9efa570aaff4d6edad8a1

check=no
case "${1:-}" in
    --check) check=yes ;;
    "") ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

boot="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if [ -n "${SCYTHE:-}" ]; then
    scythe="$SCYTHE"
    if [ "$(git -C "$scythe" rev-parse HEAD)" != "$SCYTHE_REV" ]; then
        git -C "$scythe" fetch --quiet origin
        git -C "$scythe" checkout --quiet "$SCYTHE_REV"
    fi
else
    scythe="$work/scythe"
    git clone --quiet "$SCYTHE_REPO" "$scythe"
    git -C "$scythe" checkout --quiet "$SCYTHE_REV"
fi

out="$work/LexMachine.idl"
sh "$scythe/scripts/generate.sh" "$boot/lex/Token.scythe" "$out.raw" >/dev/null
# the generator's first line, then where the file came from, and the lints
# the module allows: what Scythe writes is not held to IdyllBoot's style
# (`idyll lint --deny warnings` runs over IdyllBoot in CI)
{
    head -n 1 "$out.raw"
    echo "--"
    echo "-- From IdyllBoot/lex/Token.scythe, by Scythe $SCYTHE_REV"
    echo "-- ($SCYTHE_REPO), with IdyllBoot/scripts/lexer.sh. Scythe is MIT"
    echo "-- or Apache-2.0: src/Scythe/COPYRIGHT."
    echo
    echo '@allow("ctor-prefix", "guards", "let-chain", "repeated-path")'
    tail -n +2 "$out.raw"
} >"$out"

if [ "$check" = yes ]; then
    if diff -u "$boot/src/LexMachine.idl" "$out"; then
        echo "src/LexMachine.idl is what lex/Token.scythe makes"
    else
        echo "src/LexMachine.idl is not what lex/Token.scythe makes: run $0" >&2
        exit 1
    fi
else
    cp "$out" "$boot/src/LexMachine.idl"
    echo "wrote $boot/src/LexMachine.idl"
fi
