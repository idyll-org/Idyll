#!/bin/sh
# What a build of the checkout in the current directory is, as `key=value`
# lines for $GITHUB_OUTPUT: the crate's version (idyll-driver/Cargo.toml's),
# and the Glade and Silo a stable build pins (release/requires.stable).
#
#   sh .github/actions/build/info.sh >> "$GITHUB_OUTPUT"
#
# release.yml's `checks` reads a build with it, and apple.yml reads the
# commit of a release it builds the Apple-silicon archives for.

set -eu

version=$(sed -n 's/^version = "\(.*\)"/\1/p' idyll-driver/Cargo.toml | head -n 1)
[ -n "$version" ] || { echo "no version in idyll-driver/Cargo.toml" >&2; exit 1; }
glade=$(awk '$1 == "glade" { print $2; exit }' release/requires.stable)
silo=$(awk '$1 == "silo" { print $2; exit }' release/requires.stable)
[ -n "$glade" ] && [ -n "$silo" ] || { echo "release/requires.stable names no glade or no silo" >&2; exit 1; }
echo "version=$version"
echo "glade=$glade"
echo "silo=$silo"
echo "idyll $version; a stable build pins glade $glade and silo $silo" >&2
