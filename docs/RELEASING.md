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

`idyllup install stable` takes the newest stable (GitHub's
`/releases/latest`); `idyllup install nightly` and `idyllup install edge` the
others. `idyllup install` alone takes the channel followed already, which is
stable on a new system.

## The Apple-silicon build, when no Mac is free

Every release is meant to have an Apple-silicon build
(`idyll-aarch64-apple-darwin.tar.gz` and
`idyll-fmt-aarch64-apple-darwin.tar.gz`). GitHub's macOS arm64 runners are
at times too few, and a job that no runner takes is cancelled after a
quarter of an hour. Every build is therefore made for Apple silicon on an
Intel Mac, since one is nearly always free: it is built and checked there,
but not run, as the Android build is. A version's is then run on Apple
silicon by a job of its own (`apple-check`), which the release does not wait
for: look at it after a release, and cut the next version if it failed.

So that one missing runner does not stop a release, `release.yml` builds
Apple silicon in a job of its own (`apple`), and when that job is cancelled,
the release is still published with the other targets, as long as each
required one (x86_64 Linux and Windows) and the extension were built. Its
notes then say that the Apple-silicon build follows shortly. An Apple build
that ran and failed holds the release up, as a required target's failure
does.

`apple.yml` then fills it in. Every half hour, whenever `edge`, `nightly` or
`release` finishes, and by hand (for one tag, or all), it looks for an
`edge`, `nightly` or `v*` release (a version's only if its commit is on
`master`) that lacks the Apple-silicon archives, builds them on an Intel Mac
from the commit the release's tag points at, with the same
steps as `release.yml` (`.github/actions/build`) and the same version string
(the channel, and the day and commit of the release's name), and, in a job
of its own that alone may write, attaches them to that release by its id,
adds them to its `SHA256SUMS` and attests them. It attaches them only if the
tag still points at that commit when they are built (`edge` and `nightly`
move), and then takes the "follows shortly" sentence out of the release's
notes. With no runner free again, it starts itself again, until one is; a
build that failed three times for the same release and commit is left until
someone runs `apple.yml` by hand for its tag.

When an edge or nightly release is published without its Apple-silicon
build, the one from before it, which it replaces, keeps its own under
`edge-aarch64-apple-darwin` or `nightly-aarch64-apple-darwin`
(`.github/release/keep-apple.sh`). idyllup installs that on Apple silicon,
and says so, until the channel's own release has one: on any machine whose
build the channel's release lacks, it looks under `<channel>-<target>`.

## Checking a download

Every release has `SHA256SUMS`, the SHA-256 of each archive and of the
extension (`sha256sum -c --ignore-missing SHA256SUMS`, or `shasum -a 256 -c`
on macOS), and a build provenance attestation for each of them:

    gh attestation verify idyll-x86_64-unknown-linux-gnu.tar.gz --repo idyll-org/idyll

`scripts/install.sh` checks the runtimes it downloads against their
release's `SHA256SUMS` where it has one.

The x86_64 macOS, arm64 Linux and Android builds are experimental: a release
may lack them, and nothing fills them in later.

## Which runtimes a build needs

Each `idyll` archive carries a `requires` file naming the Glade and Silo it
was built and tested with, which idyllup installs beside it:

- edge and nightly builds: `release/requires`, a nightly of each, built on a
  day or later (`glade nightly 2026-12-21`). They are built against Glade's
  and Silo's nightly builds (edge against their edge builds).
- stable builds: `release/requires.stable`, a version of each
  (`glade 0.1.1`), and they are built and tested against exactly those
  releases.

So a stable Idyll never depends on a moving nightly.

## Cutting a version

1. Release the runtimes it needs, if `release/requires.stable` names a
   version of them not released yet: in Glade and in Silo, set the version
   in `Cargo.toml` in a pull request, and once it has merged cut it from
   `main`, as in step 3:

       gh workflow run cut-release.yml --repo idyll-org/Glade -f version=X.Y.Z

2. In this repository, in one pull request: set `version` in
   `idyll-driver/Cargo.toml`, `idyll-eval/Cargo.toml` and
   `compiler/Cargo.toml` (and their `Cargo.lock`s, and `idyll-props/`'s), write
   `release/notes/X.Y.Z.md` if the version wants more said than the list of
   its pull requests, and set `release/requires.stable` to the runtimes
   of step 1.
3. Once it has merged, cut it from `master`:

       gh workflow run cut-release.yml -f version=X.Y.Z

   `cut-release.yml` waits for `ci` to pass on `master`'s commit, makes the
   tag, and starts `release.yml` on it with `channel: stable`. Anyone who may
   push tags can push it by hand instead, once `ci` has passed:

       git tag vX.Y.Z <commit> && git push origin vX.Y.Z

   Claude's sessions cannot push a tag, but can start a workflow, which is
   why `cut-release.yml` is there. Every idyll-org repository has the same
   `cut-release.yml` and `.github/release/checks.sh`, the checks it runs:
   Glade, Silo and idyllup for their versions in step 1 and beyond, and each
   package, whose `release.yml` publishes the tag that a dependency's
   `version = "0.2"` resolves to.

`release.yml` then checks, before it builds anything for publishing:

- the tag is `v` and `idyll-driver/Cargo.toml`'s version;
- the commit is on `master`, and `ci`'s `check` passed on it (it waits for a
  `ci` still running);
- no release of that version is there already: a version is published once,
  and a fix is the next version;
- the Glade and Silo that `release/requires.stable` names are released.

It builds every target, smoke-tests the builds it can run, and publishes the
release (without Apple silicon's archives, which follow, when no Mac was free; see
above) as the latest. Its notes are `release/notes/X.Y.Z.md`, if that is
there, then GitHub's list of the pull requests merged since the version
before.

There are no alphas, betas or release candidates: what comes before a
version is a nightly or an edge build, and `release.yml` refuses a version
with a pre-release part (`0.2.0-beta.1`).

idyllup is released the same way from its repository (its `release.yml`
checks that the tag is its `Cargo.toml` version).

## The alpha

`v0.1.0-alpha` was a rolling release: one tag, moved and rebuilt by hand.
It is left as it is, and there will not be another; the first version,
0.1.0, is the release after it.
