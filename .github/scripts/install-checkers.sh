#!/bin/sh
# Installs the versions of rumdl and betterleaks that kuma needs, for the system that runs the script.
set -eu

rumdl=https://github.com/rvben/rumdl/releases/download/v0.4.4/rumdl-v0.4.4
betterleaks=https://github.com/betterleaks/betterleaks/releases/download/v2.0.3/betterleaks_2.0.3
install="$(dirname "$0")/install-pinned.sh"

case "$(uname -s)-$(uname -m)" in
Linux-x86_64)
    "$install" rumdl "$rumdl-x86_64-unknown-linux-musl.tar.gz" 790ee6380c6dc5488f66eb8bfdcf0148132641cd797db89f2b7ad75a950f88c0
    "$install" betterleaks "${betterleaks}_linux_x64.tar.gz" 08300905d9c526a19712779ba05084a734ed9fdcc633da72a8ec4a708a6ba2ac
    ;;
Linux-aarch64)
    "$install" rumdl "$rumdl-aarch64-unknown-linux-musl.tar.gz" d7ac186cd48b5f7740c985f1106a4f1be761e852d273aa1d1bd2d6b29547b45a
    "$install" betterleaks "${betterleaks}_linux_arm64.tar.gz" 8790663ed57553f56aa8b750773c745fc900a5bf88055a224317fea37f096927
    ;;
Darwin-arm64)
    "$install" rumdl "$rumdl-aarch64-apple-darwin.tar.gz" 6ee1a1063538cc8d999634d050540ce52f9dc4b166fc667d140d5703bfd0ff92
    "$install" betterleaks "${betterleaks}_darwin_arm64.tar.gz" 66b4ee570aeb0a8183503c89f39c5f619a526756ddc07ceaf67e7903754b7fce
    ;;
MINGW*-x86_64)
    "$install" rumdl "$rumdl-x86_64-pc-windows-msvc.zip" 30eff563102c7d9012294ca371e7230ffba347dc3f61a389a6ddcee57b31e519
    "$install" betterleaks "${betterleaks}_windows_x64.zip" 16a54819cfa171e42f71ff2814ae88c4bd6d29761b53d2c62b0d0b50f059b2f6
    ;;
*)
    echo "install-checkers: no pinned programs for $(uname -s) on $(uname -m)" >&2
    exit 1
    ;;
esac
