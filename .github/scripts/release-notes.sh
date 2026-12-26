#!/bin/sh
# Prints the part of CHANGELOG.md for a version, as the notes of its release.
# Usage: release-notes.sh <version> [--publish]
# Without --publish, a version that has no part gets the part "Unreleased".
# With --publish, the script fails unless the commit is ready to be released.
set -eu

version=$1
mode=${2:-}

fail() {
    echo "release-notes: $1" >&2
    exit 1
}

# The lines from the first text of a part to the next part, or to the links at the end of the file.
part() {
    awk -v heading="## [$1]" '
        /^## / || /^\[[^]]*\]: / { on = 0 }
        index($0, heading) == 1 { on = 1; next }
        on && (text || /[^[:space:]]/) { text = 1; print }
    ' CHANGELOG.md
}

notes=$(part "$version")
unreleased=$(part Unreleased)

if [ "$mode" = --publish ]; then
    [ "${GITHUB_REF:-}" = refs/heads/main ] || fail "a release comes from main, not from ${GITHUB_REF:-here}"
    # kuma reads only three plain numbers as a release.
    printf '%s\n' "$version" | grep -Eqx '(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)' ||
        fail "$version is not a release number such as 1.2.3"
    grep -Eq "^## \[$version\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" CHANGELOG.md ||
        fail "CHANGELOG.md has no part [$version] with a date"
    [ -z "$unreleased" ] || fail "CHANGELOG.md has entries under Unreleased that the release would not name"
    tag=$(git ls-remote --tags origin "refs/tags/v$version")
    [ -z "$tag" ] || fail "the tag v$version exists already"
elif [ -z "$notes" ]; then
    notes=$unreleased
fi

[ -n "$notes" ] || fail "CHANGELOG.md has no entries for $version"
printf '%s\n' "$notes"
