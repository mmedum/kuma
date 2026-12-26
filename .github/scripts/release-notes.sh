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

# The lines of a part from its first text on, without the addresses of links.
part() {
    awk -v heading="## [$1]" '
        /^\[[^]]*\]: / { next }
        /^## / { on = 0 }
        index($0, heading) == 1 { on = 1; next }
        on && (text || /[^[:space:]]/) { text = 1; print }
    ' CHANGELOG.md
}

notes=$(part "$version")
unreleased=$(part Unreleased)

if [ "$mode" = --publish ]; then
    [ "${GITHUB_REF:-}" = refs/heads/main ] || fail "a release comes from main, not from ${GITHUB_REF:-here}"
    # kuma reads only three plain numbers as a release.
    number='(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)'
    printf '%s\n' "$version" | grep -Eqx "$number" ||
        fail "$version is not a release number such as 1.2.3"
    grep -Eq "^## \[$version\] - [0-9]{4}-[0-9]{2}-[0-9]{2}$" CHANGELOG.md ||
        fail "CHANGELOG.md has no part [$version] with a date"
    [ -z "$unreleased" ] || fail "CHANGELOG.md has entries under Unreleased that the release would not name"
    # No machine that has a higher release would hear of this one.
    tags=$(git ls-remote --tags --refs origin 'refs/tags/v*')
    released=$(printf '%s\n' "$tags" | sed 's|.*refs/tags/v||' | grep -Ex "$number" | sort -V | tail -n 1)
    highest=$(printf '%s\n' "$released" "$version" | sort -V | tail -n 1)
    [ "$version" != "$released" ] && [ "$version" = "$highest" ] ||
        fail "$version is not higher than the release $released"
elif [ -z "$notes" ]; then
    notes=$unreleased
fi

[ -n "$notes" ] || fail "CHANGELOG.md has no entries for $version"
printf '%s\n' "$notes"
