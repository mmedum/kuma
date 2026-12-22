#!/bin/sh
# Installs one program from a release archive into ~/.cargo/bin.
# Usage: install-pinned.sh <program> <url> <sha256>
# The script stops when the archive does not match the checksum.
set -eu

program=$1
url=$2
sha256=$3

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT

curl --silent --show-error --fail --location --output "$dir/archive" "$url"
# macOS has shasum and not always sha256sum.
if command -v sha256sum >/dev/null; then sum=sha256sum; else sum="shasum -a 256"; fi
echo "$sha256  $dir/archive" | $sum --check >&2
mkdir "$dir/out"
case $url in
*.zip)
    unzip -q "$dir/archive" -d "$dir/out"
    program=$program.exe
    ;;
*) tar -xzf "$dir/archive" -C "$dir/out" ;;
esac
binary=$(find "$dir/out" -type f -name "$program" | head -n 1)
if [ -z "$binary" ]; then
    echo "install-pinned: no file named $program in $url" >&2
    exit 1
fi
mkdir -p "$HOME/.cargo/bin"
install -m 755 "$binary" "$HOME/.cargo/bin/$program"
"$HOME/.cargo/bin/$program" --version
