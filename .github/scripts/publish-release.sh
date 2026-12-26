#!/bin/sh
# Publishes a release with its files, and makes its tag on the commit GITHUB_SHA.
# Usage: publish-release.sh <version> <notes file> <file>...
# The files go into a draft first, because GitHub locks the files of a published release.
set -eu

version=$1
notes=$2
shift 2
tag=v$version

fail() {
    echo "publish-release: $1" >&2
    exit 1
}

# With an existing tag, GitHub would publish the commit of that tag.
found=$(git ls-remote --tags origin "refs/tags/$tag")
[ -z "$found" ] || fail "the tag $tag exists already"

# A run that failed can leave its draft behind.
releases=$(gh api --paginate "repos/$GH_REPO/releases" --jq '.[] | "\(.id) \(.draft) \(.tag_name)"')
for draft in $(printf '%s\n' "$releases" | awk -v tag="$tag" '$2 == "true" && $3 == tag { print $1 }'); do
    gh api --method DELETE "repos/$GH_REPO/releases/$draft"
done

gh release create "$tag" --draft --target "$GITHUB_SHA" --title "kuma $version" --notes-file "$notes" "$@"
gh release edit "$tag" --draft=false

locked=$(gh api "repos/$GH_REPO/releases/tags/$tag" --jq .immutable)
[ "$locked" = true ] || fail "$tag is published, but GitHub did not lock it: turn on immutable releases"
