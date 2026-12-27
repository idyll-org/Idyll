# What IdyllBoot/ needs for versions as semver has them

`idyll-driver/src/semver.rs` changed in two ways, and
`IdyllBoot/src/Semver.idl`, which says what it says, has to change with it.
Until it does, `compiler/idyllic/tests/boot.rs` fails on `SEMVER_CORNERS`
(`compiler/idyllic/tests/support/driver.rs`), which has two new cases.

1. **What follows the numbers is checked when a version is read**, not only
   when it is a package's own. `parseVersion` answers `Nothing` where
   - the pre-release or the build metadata has an empty field, or anything
     but letters, digits and `-` between its dots (`tailOk`): `1.9.0+`,
     `1.9.0+bad_extra`, `1.9.0+a+b`, `1.0.0-rc..1`, `1.0.0-.`;
   - a field of the pre-release is a number with a zero in front of it:
     `1.0.0-rc.01`, `1.0.0-00`. `1.0.0-0`, `1.0.0-0a` and `1.0.0+007` are
     versions still.

   Metadata that is well formed is dropped, as before. `isPackageVersion` is
   then no more than "no `v` in front, and `parseVersion` reads it", so
   `preTail` and `preByte` can go. (`tailOk ""` is `False`: ask it in
   `parseVersion`, of a tail there is, and not in `versionOf`, which is given
   `""` for a release.)
2. **A number in a pre-release may be of any size.** `comparePre` compares two
   numbers with `compareNumbers` as they are written: none has a zero in front
   any more, and none is 0 for being past a `u64`. `preNumber` and
   `leadingZeros` can go. (`fitsU64` stays for the major, minor and patch.)
