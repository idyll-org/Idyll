#!/bin/sh
# Write IdyllBoot's lexer machine again: src/LexMachine.idl, from the token
# declaration lex/Token.scythe, by the generator of the Scythe package
# IdyllBoot depends on: vendor/Scythe, the commit scripts/vendor.sh pins of
# https://github.com/idyll-org/scythe.
#
#   IdyllBoot/scripts/lexer.sh           write src/LexMachine.idl
#   IdyllBoot/scripts/lexer.sh --check   write it aside, and fail if it is
#                                        not what is checked in
#
# It needs `idyll` (or IDYLL naming one), which builds and runs a small
# program over vendor/Scythe; not the network. `cargo test` does not run
# this. Run it whenever the declaration changes, or when Scythe's pin is
# moved (scripts/vendor.sh), which the header it writes names.

set -eu

check=no
case "${1:-}" in
    --check) check=yes ;;
    "") ;;
    *) echo "usage: $0 [--check]" >&2; exit 2 ;;
esac

boot="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
idyll="${IDYLL:-idyll}"

SCYTHE_REPO=https://github.com/idyll-org/scythe
SCYTHE_REV=$(awk '$1 == "Scythe" { print $3 }' "$boot/scripts/vendor.sh")
[ -n "$SCYTHE_REV" ] || { echo "$0: scripts/vendor.sh pins no Scythe" >&2; exit 1; }

# The generator: the declaration in one file, the module of its lexer
# written to another, by `Scythe.generate`, as Scythe's own
# scripts/generate.sh runs it (and then sets it out with `idyll fmt`)
mkdir -p "$work/Generate/src"
{
    echo '[package]'
    echo 'name = "Generate"'
    echo 'version = "0.1.0"'
    echo
    echo '[dependencies]'
    echo "Scythe = { path = \"$boot/vendor/Scythe\" }"
} >"$work/Generate/Idyll.toml"
cat >"$work/Generate/src/Main.idl" <<'END'
use Scythe (generate)

main : () -> () ! Eff
main u =
  case args () of
    from :: to :: Nil ->
      case readToString from of
        Err why -> stop (from ++ ": " ++ why)
        Ok source ->
          case generate source of
            Err why -> stop (from ++ ": " ++ why)
            Ok out ->
              case writeString to out of
                Err why -> stop (to ++ ": " ++ why)
                Ok _ -> ()
    _ -> stop "usage: Generate DECLARATION OUTPUT"

stop : String -> () ! Eff
stop msg = let _ = writeError (msg ++ "\n") in exit 1
END

out="$work/LexMachine.idl"
(cd "$work/Generate" && "$idyll" run -- "$boot/lex/Token.scythe" "$out.raw")
"$idyll" fmt "$out.raw" >/dev/null 2>&1 || true
# the generator's first line, then where the file came from, and the lints
# the module allows: what Scythe writes is not held to IdyllBoot's style
# (`idyll lint --deny warnings` runs over IdyllBoot in CI)
{
    head -n 1 "$out.raw"
    echo "--"
    echo "-- From IdyllBoot/lex/Token.scythe, by Scythe $SCYTHE_REV"
    echo "-- ($SCYTHE_REPO), vendor/Scythe, with IdyllBoot/scripts/lexer.sh."
    echo "-- Scythe is MIT or Apache-2.0: vendor/Scythe/COPYRIGHT."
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
