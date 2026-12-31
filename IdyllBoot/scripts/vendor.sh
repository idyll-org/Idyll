#!/bin/sh
# Vendor Lingua (https://github.com/idyll-org/lingua) and the packages it
# depends on into IdyllBoot/vendor/, one package directory each, at the
# commits pinned here: each repository's tree as it is at its pin, its git
# dependencies made path dependencies on the package beside it, and what
# vendor/README.md says is left out, left out. Its source and its licence
# and notice files are kept as they are.
#
#   IdyllBoot/scripts/vendor.sh           write IdyllBoot/vendor/<Package>/ again
#   IdyllBoot/scripts/vendor.sh --check   write them aside, and fail if they
#                                         are not what is checked in
#
# It needs git and the network, to fetch the repositories; VENDOR_FROM
# names a directory of checkouts of them to use instead, each under its
# repository's name (lingua, Scythe, ...), which are fetched only if they
# do not have the pinned commit. `cargo test` does not run this: the tests
# cannot reach the repositories. Run it when a pin is moved, and update
# IdyllBoot/vendor/README.md with it. vendor/README.md is not written here.

set -eu

# Each package: its directory under vendor/, its repository, and the commit
# pinned. Scythe's is the one src/LexMachine.idl was made by
# (scripts/lexer.sh); the rest are their repositories' heads when vendored.
pins='
Lingua https://github.com/idyll-org/lingua 4d445b1acf461133fbbe143fa9471c4caa960bc6
Scythe https://github.com/idyll-org/Scythe 175d53967d67ea020cf9efa570aaff4d6edad8a1
Nettle https://github.com/idyll-org/Nettle 272da4f307eb79c8d2bb234c7b4d06663850593d
Pretty https://github.com/idyll-org/Pretty 465734a4e5686ec168944f36a40f077e914af177
Fuzzy https://github.com/idyll-org/Fuzzy 23c348848f7965bf0a3e138661a18e01c58ec1e0
Doodle https://github.com/idyll-org/Doodle 657f50d2d78279c78daa341d03dc4ff35d18418e
LineEditor https://github.com/idyll-org/LineEditor 59d0d95c09a2f04ac2007ca5564ca8d143f4aafa
Bloom https://github.com/idyll-org/Bloom 6fb82030359db0a0ff4ca07507cc33d4115b94e4
UnicodeWidth https://github.com/idyll-org/UnicodeWidth 6b04372b1ef331d92f87798b806895e34245e950
'

# What is left out of every package: its lock file (a path dependency is
# whatever is beside it, which a lock does not pin), its CI, the scripts
# that write its generated tables, and its notes for agents.
dropped='Idyll.lock .github scripts CLAUDE.md'

# And what is left out of one: its examples and benchmarks, packages of
# their own that build against it (vendor/README.md).
dropped_from() {
    case $1 in
        Lingua) echo examples ;;
        Scythe) echo Bench Example ;;
        *) ;;
    esac
}

check=no
case "${1:-}" in
    --check) check=yes ;;
    "") ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

boot="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
out="$work/vendor"
mkdir -p "$out"

printf '%s\n' "$pins" | while read -r name repo rev; do
    [ -n "$name" ] || continue
    if [ -n "${VENDOR_FROM:-}" ]; then
        src="$VENDOR_FROM/$(basename "$repo")"
        git -C "$src" cat-file -e "$rev^{commit}" 2>/dev/null || git -C "$src" fetch --quiet origin
    else
        src="$work/repos/$name"
        git clone --quiet --no-checkout "$repo" "$src"
    fi
    mkdir -p "$out/$name"
    git -C "$src" archive "$rev" | tar -x -C "$out/$name"
    for d in $dropped $(dropped_from "$name"); do
        rm -rf "${out:?}/$name/$d"
    done
    # each git dependency, a path dependency on the package beside it, the
    # directory named as its repository is (Doodle's `Anstyle` is Bloom)
    sed 's|{ git = "https://github.com/idyll-org/\([A-Za-z]*\)", branch = "main" }|{ path = "../\1" }|' \
        "$out/$name/Idyll.toml" >"$work/Idyll.toml"
    mv "$work/Idyll.toml" "$out/$name/Idyll.toml"
    if grep -q 'git *=' "$out/$name/Idyll.toml"; then
        echo "$name/Idyll.toml has a git dependency this cannot make a path dependency" >&2
        exit 1
    fi
done

names=$(printf '%s\n' "$pins" | awk 'NF { print $1 }')
if [ "$check" = yes ]; then
    bad=no
    for name in $names; do
        diff -r "$boot/vendor/$name" "$out/$name" || bad=yes
    done
    if [ "$bad" = no ]; then
        echo "vendor/ is what the pins make"
    else
        echo "vendor/ is not what the pins make: run $0" >&2
        exit 1
    fi
else
    for name in $names; do
        rm -rf "${boot:?}/vendor/$name"
        cp -R "$out/$name" "$boot/vendor/$name"
    done
    echo "wrote $boot/vendor/{$(echo $names | tr ' ' ',')}"
fi
