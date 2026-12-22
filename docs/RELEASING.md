# Releasing Idyll

Idyll is published on three channels, each a GitHub release of this
repository whose assets are the archives idyllup installs
(`idyll-<target>.tar.gz`, `idyll-fmt-<target>.tar.gz`, `.zip` on Windows,
and the VS Code extension). Glade and Silo, the runtimes Idyll's programs
run on, and idyllup itself, are released the same way from their own
repositories.

| channel | what it is | tag | built by | `idyll --version` |
| ------- | ---------- | --- | -------- | ----------------- |
| stable  | a version, cut by hand | `vX.Y.Z`, pushed once, never moved | `release.yml` | `0.1.0 (2026-12-22 1a2b3c4)` |
| nightly | `master`, once a day when it has moved | `nightly`, moves | `nightly.yml` | `0.1.0-nightly (…)` |
| edge    | `master`, each time it moves | `edge`, moves | `edge.yml` | `0.1.0-edge (…)` |

`idyllup install` takes the newest stable (GitHub's `/releases/latest`);
`idyllup install nightly` and `idyllup install edge` the others.

## Which runtimes a build needs

Each `idyll` archive carries a `requires` file naming the Glade and Silo it
was built and tested with, which idyllup installs beside it:

- edge and nightly builds: `release/requires`, a nightly of each, built on a
  day or later (`glade nightly 2026-12-21`). They are built against Glade's
  and Silo's nightly builds (edge against their edge builds).
- stable builds: `release/requires.stable`, a version of each
  (`glade 0.1.0`), and they are built and tested against exactly those
  releases.

So a stable Idyll never depends on a moving nightly.

## Cutting a version

1. Release the runtimes it needs, if `release/requires.stable` names a
   version of them not released yet: in Glade and in Silo, set the version
   in `Cargo.toml` in a pull request, and once it has merged push the tag
   from `main`:

       git tag v0.1.0 && git push origin v0.1.0

2. In this repository, in one pull request: set `version` in
   `idyll-driver/Cargo.toml`, and `release/requires.stable` to the runtimes
   of step 1.
3. Once it has merged and `ci` has passed on `master`, tag that commit:

       git tag v0.1.0 <commit> && git push origin v0.1.0

`release.yml` then checks, before it builds anything for publishing:

- the tag is `v` and `idyll-driver/Cargo.toml`'s version;
- the commit is on `master`, and `ci`'s `check` passed on it (it waits for a
  `ci` still running);
- no release of that version is there already: a version is published once,
  and a fix is the next version;
- the Glade and Silo that `release/requires.stable` names are released.

It builds every target, smoke-tests the builds it can run, and publishes the
release with GitHub's list of the pull requests merged since the version
before. A version with a pre-release part (`0.2.0-beta.1`) is published as a
pre-release, which `idyllup install` does not take; any other becomes the
latest.

idyllup is released the same way from its repository (its `release.yml`
checks that the tag is its `Cargo.toml` version).

## The alpha

`v0.1.0-alpha` was a rolling release: one tag, moved and rebuilt by hand.
It is left as it is; the first version is the release after it.
