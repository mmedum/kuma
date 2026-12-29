#!/bin/sh
# Checks a made-up store with the checker of the Open Knowledge Format, from the repository of its specification.
# Usage: check-okf.sh <kuma>
# It needs uv, rumdl, betterleaks, and the network for the pinned checker and its Python package.
set -eu

commit=dfef2d1572aba0f9a1b7d305f6cf02836b62cce1
sha256=7f92df7d6a2118a5b7e5c388aa97de48f6ad31b942abc9e2fc7d344830661f49
url=https://raw.githubusercontent.com/open-knowledge-format/open-knowledge-format/$commit/skills/okf-generate/scripts/validate.py

program=$(realpath "$1")
requirements=$(realpath "$(dirname "$0")/requirements-okf.txt")
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

curl --silent --show-error --fail --location --output "$dir/validate.py" "$url"
found=$(sha256sum "$dir/validate.py" | cut -d ' ' -f 1)
if [ "$found" != "$sha256" ]; then
    echo "check-okf: $url has the checksum $found, not $sha256" >&2
    exit 1
fi

uv venv --quiet --python '>=3.9' "$dir/venv"
uv pip install --quiet --python "$dir/venv" --only-binary :all: --require-hashes --requirement "$requirements"

# The store and the settings of the person who runs this take no part.
export HOME="$dir/home" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$dir/home/gitconfig" GIT_ALLOW_PROTOCOL=file:ssh
unset KUMA_STORE XDG_CONFIG_HOME XDG_DATA_HOME
mkdir "$dir/home"
git config --file "$GIT_CONFIG_GLOBAL" user.name "Jane Doe"
git config --file "$GIT_CONFIG_GLOBAL" user.email jane@example.com

store=$dir/store
kuma() {
    "$program" "$@"
}
new() {
    kuma new "$@" --store "$store" >/dev/null
}
okf() {
    "$dir/venv/bin/python" -I "$dir/validate.py" "$store"
}

kuma init "$store" >/dev/null
export KUMA_STORE="$store"
echo "Larch lasts 25 years." >"$dir/larch.txt"
new project --name shed --title Shed --description "A shed for tools." --origin owner
new person --name jane-doe --title "Jane Doe" --description "The carpenter." --origin owner
new source --name larch --title Larch --description "How long it lasts." --origin external --file "$dir/larch.txt"
source=$(cd "$store" && ls sources/*.md)
new concept --name timber --title Timber --description "Timber for walls." --origin claude
new fact --name height --title Height --description "The height of the wall." --origin claude --field "rests_on=[people/jane-doe.md]"
new decision --name cedar --title "Use cedar" --description "Cedar for the walls." --origin owner \
    --field decided=2026-12-01 --field project=projects/shed.md
new decision --name larch --title "Use larch" --description "Larch for the walls." --origin owner \
    --field decided=2026-12-20 --field project=projects/shed.md --field replaces=decisions/2026-12-01-cedar.md \
    --field "rests_on=[concepts/timber.md, $source]"
old=$store/decisions/2026-12-01-cedar.md
sed -e 's/^status: stable$/status: deprecated/' \
    -e 's|^superseded_by:$|superseded_by: /decisions/2026-12-20-larch.md|' "$old" >"$dir/old.md"
cp "$dir/old.md" "$old"
mkdir -p "$store/history"
cat >"$store/history/projects-shed-1.md" <<'END'
---
type: history
title: Shed, older lines
description: The older lines of the shed.
created: 2026-12-20
updated: 2026-12-20
origin: owner
page: projects/shed.md
---

Older lines of [Shed](../projects/shed.md).

## Entries

- 2026-12-02 | The floor is done | owner
END

(cd "$store" && git add --all && git commit --quiet --message "Made-up items")
kuma check
okf >"$dir/report" || { cat "$dir/report"; exit 1; }
tail -n 1 "$dir/report"

# Each file that the checker calls an error must be one for kuma too.
page=$store/projects/shed.md
cp "$page" "$dir/page.md"
refused() {
    if okf >"$dir/report"; then
        echo "check-okf: the checker of the format accepts this case: $1" >&2
        exit 1
    fi
    status=0
    kuma check >"$dir/report" 2>&1 || status=$?
    if [ "$status" != 1 ]; then
        cat "$dir/report"
        echo "check-okf: kuma check ends with $status, not 1, for this case: $1" >&2
        exit 1
    fi
    cp "$dir/page.md" "$page"
    rm -f "$store/people/index.md" "$store/people/log.md"
}
sed 's/^state: active$/&\nstate: paused/' "$dir/page.md" >"$page"
refused "a field that appears twice"
sed 's/^title: Shed$/title: Shed: the "plan/' "$dir/page.md" >"$page"
refused "fields that are no YAML"
cp "$store/people/jane-doe.md" "$store/people/index.md"
refused "an index.md in a folder, with fields"
cp "$store/people/jane-doe.md" "$store/people/log.md"
refused "a log.md with fields"
printf '# Log\n\n## Yesterday\n' >"$store/people/log.md"
refused "a log.md with a heading that is no date"
kuma check >/dev/null
echo "check-okf: kuma refuses each of the 5 cases that the checker of the format refuses"
