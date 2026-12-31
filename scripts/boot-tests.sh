#!/bin/sh
# IdyllBoot/'s comparisons with this compiler (compiler/idyllic/tests/boot.rs),
# in the parts CI runs side by side (.github/workflows/ci.yml): building
# IdyllBoot/ takes minutes, as does each time it checks Std, so one job builds
# it, and the tests, for the jobs that each run a part of them.
#
#   scripts/boot-tests.sh build DIR     both, put in DIR
#   scripts/boot-tests.sh part N DIR    part N of the tests, with what is there
#   scripts/boot-tests.sh night DIR     those too long for a pull request
#
# Without parts: `cargo test --test boot`, in compiler/.
set -eu

# The parts, but for the last, as the tests of each: about as long as each
# other. The last is every test not named here, so one that is added is run
# whether or not it is put in a part.
part1='
boot_holds_cut_as_this_compiler_does
boot_holds_cut_written_out_as_this_compiler_does
boot_checks_the_cfg_corners_as_this_compiler_does
boot_renames_and_orders_the_cfg_corners_as_this_compiler_does
boot_matches_on_another_packages_match_patterns_as_this_compiler_does
'
part2='
boot_lowers_as_this_compiler_does
boot_lowers_the_corners_as_this_compiler_does
boot_links_as_this_compiler_does
boot_lexes_and_lays_out_as_this_compiler_does
boot_parses_as_this_compiler_does
'
part3='
boot_builds_as_the_driver_does
boot_embeds_as_this_compiler_does
boot_embeds_in_a_package_as_this_compiler_does
boot_evaluates_as_idyll_eval
boot_expands_macros_as_this_compiler_does
boot_runs_as_the_driver_does
boot_runs_out_of_fuel_as_idyll_eval
boot_evaluates_the_spec_programs_as_idyll_eval
'
last=4

# Those run at night (.github/workflows/properties.yml), `#[ignore]`d
night='
boot_stops_a_derive_that_never_ends_as_this_compiler_does
'

usage() {
  sed -n 's/^#   //p' "$0" >&2
  exit 2
}

root=$(cd "$(dirname "$0")/.." && pwd)

build() {
  mkdir -p "$1"
  dir=$(cd "$1" && pwd)
  cd "$root/compiler"
  tests=$(cargo test --locked -p idyllic --test boot --no-run --message-format=json |
    sed -n 's/.*"name":"boot".*"executable":"\([^"]*\)".*/\1/p')
  [ -x "$tests" ] || { echo "boot-tests.sh: no test executable was built" >&2; exit 1; }
  cp "$tests" "$dir/tests"
  # IdyllBoot/, as the tests build it (`boot()`): through the driver, with
  # what it depends on (IdyllBoot/vendor/), into IdyllBoot/target/
  cd "$root/compiler/idyllic"
  env -u IDYLL_BOOT_BUILT -u IDYLL_BOOT_SKIP RUST_MIN_STACK=268435456 \
    "$tests" --exact --ignored boot_is_built_as_the_driver_builds_it
  cp "$root/IdyllBoot/target/IdyllBoot" "$dir/IdyllBoot"
}

part() {
  dir=$(cd "$2" && pwd)
  # (an artifact keeps no file's mode)
  chmod +x "$dir/tests" "$dir/IdyllBoot"
  # a name that is no test's would be run by no part, and say nothing
  all=$("$dir/tests" --list | sed -n 's/: test$//p')
  for name in $part1 $part2 $part3 $night; do
    printf '%s\n' "$all" | grep -qx "$name" || { echo "boot-tests.sh: there is no test $name" >&2; exit 1; }
  done
  # where cargo runs them, on the stack it gives them (.cargo/config.toml)
  cd "$root/compiler/idyllic"
  RUST_MIN_STACK=268435456
  IDYLL_BOOT_BUILT="$dir/IdyllBoot"
  export RUST_MIN_STACK IDYLL_BOOT_BUILT
  case $1 in
    1) exec "$dir/tests" --exact $part1 ;;
    2) exec "$dir/tests" --exact $part2 ;;
    3) exec "$dir/tests" --exact $part3 ;;
    night) exec "$dir/tests" --exact --ignored $night ;;
    "$last")
      skip=
      for name in $part1 $part2 $part3; do skip="$skip --skip $name"; done
      exec "$dir/tests" --exact $skip
      ;;
    *) usage ;;
  esac
}

case ${1-} in
  build) [ $# = 2 ] || usage; build "$2" ;;
  part) [ $# = 3 ] || usage; part "$2" "$3" ;;
  night) [ $# = 2 ] || usage; part night "$2" ;;
  *) usage ;;
esac
