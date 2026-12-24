#!/usr/bin/env bash
# Keep the Apple-silicon build of a channel's release that is about to be
# replaced by one without any.
#
#   keep-apple.sh TAG      edge.yml and nightly.yml, before they replace the
#                          release TAG (`edge`, `nightly`), when no Mac was
#                          free to build the new one for Apple silicon
#
# If TAG's release has its Apple-silicon archives, they are published again,
# as they are, in a pre-release under `TAG-aarch64-apple-darwin`, in place of
# the one there: the same archives, a SHA256SUMS of theirs, the same name
# (`nightly <day> <commit>`, which says which build it is), at the same
# commit. If it has none, what is there already is the newest there is, and
# stays. idyllup installs it on Apple silicon while TAG's own has none.
#
# What is kept is never older than a build someone could have installed from
# TAG: if that cannot be made sure of -- TAG has no release to look at, or
# this fails part way -- the one there is deleted, and idyllup leaves what is
# installed as it is. Answers `kept` or `none` on its last line: whether
# there is one now.
#
# Needs GH_TOKEN (writing releases) and GITHUB_REPOSITORY, and to be run in a
# checkout that may push.

set -euo pipefail

tag=${1:?usage: keep-apple.sh TAG}
target=aarch64-apple-darwin
kept="$tag-$target"
files=("idyll-$target.tar.gz" "idyll-fmt-$target.tar.gz")

drop() {
  gh release delete "$kept" --repo "$GITHUB_REPOSITORY" --yes || true
}
# Whatever stops this before its end.
done=false
trap '$done || { echo "::warning::the Apple-silicon build of the $tag release being replaced was not kept"; drop; echo none; }' EXIT

release=$(gh api "repos/$GITHUB_REPOSITORY/releases/tags/$tag")
for f in "${files[@]}"; do
  if ! jq -e --arg f "$f" 'any(.assets[]; .name == $f)' <<< "$release" >/dev/null; then
    echo "the $tag release has no $f: $kept is left as it is"
    done=true
    if gh release view "$kept" --repo "$GITHUB_REPOSITORY" >/dev/null 2>&1; then echo kept; else echo none; fi
    exit 0
  fi
done
name=$(jq -r .name <<< "$release")
# In full: a branch may have the tag's name.
sha=$(gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/$tag" --jq .object.sha)
commit=${name##* }
if ! [[ "$commit" =~ ^[0-9a-f]{7,40}$ && "$sha" == "$commit"* ]]; then
  echo "$tag is at $sha, and its release is called '$name': not kept" >&2
  exit 1
fi

dir=$(mktemp -d)
gh release download "$tag" --repo "$GITHUB_REPOSITORY" --dir "$dir" \
  --pattern "${files[0]}" --pattern "${files[1]}" --pattern SHA256SUMS
(
  cd "$dir"
  grep -F "$target" SHA256SUMS > kept.sums
  mv kept.sums SHA256SUMS
  sha256sum -c SHA256SUMS
)
git fetch -q --depth 1 origin "$sha"
git tag -f "$kept" "$sha"
git push -f origin "refs/tags/$kept"
drop
gh release create "$kept" "${files[@]/#/$dir/}" "$dir/SHA256SUMS" \
  --repo "$GITHUB_REPOSITORY" \
  --verify-tag \
  --prerelease \
  --title "$name" \
  --notes "The newest \`$tag\` build for Apple silicon ($target) from before a \`$tag\` release that was published without one. \`idyllup install $tag\` installs it on Apple silicon until the \`$tag\` release has its own."
done=true
echo kept
