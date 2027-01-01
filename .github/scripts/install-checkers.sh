#!/bin/sh
# Installs the versions of rumdl and betterleaks that kuma needs, for the system that runs the script.
set -eu

rumdl=https://github.com/rvben/rumdl/releases/download/v0.5.0/rumdl-v0.5.0
betterleaks=https://github.com/betterleaks/betterleaks/releases/download/v2.0.3/betterleaks_2.0.3
install="$(dirname "$0")/install-pinned.sh"

case "$(uname -s)-$(uname -m)" in
Linux-x86_64)
    "$install" rumdl "$rumdl-x86_64-unknown-linux-musl.tar.gz" f660601f20a11ed80117a208ecee1d63cf8a7dae5296710353e42c15cc9c52b4
    "$install" betterleaks "${betterleaks}_linux_x64.tar.gz" 08300905d9c526a19712779ba05084a734ed9fdcc633da72a8ec4a708a6ba2ac
    ;;
Linux-aarch64)
    "$install" rumdl "$rumdl-aarch64-unknown-linux-musl.tar.gz" a07301e82731e438f6cec0d688b215775ba19df85acce8c867cba4c1ab75fc51
    "$install" betterleaks "${betterleaks}_linux_arm64.tar.gz" 8790663ed57553f56aa8b750773c745fc900a5bf88055a224317fea37f096927
    ;;
Darwin-arm64)
    "$install" rumdl "$rumdl-aarch64-apple-darwin.tar.gz" 8c2f7b8fb0803966ca4cc3e0a037bcffef89aba862a1ba8f03d72d5aeee25dca
    "$install" betterleaks "${betterleaks}_darwin_arm64.tar.gz" 66b4ee570aeb0a8183503c89f39c5f619a526756ddc07ceaf67e7903754b7fce
    ;;
MINGW*-x86_64)
    "$install" rumdl "$rumdl-x86_64-pc-windows-msvc.zip" c2da1f27c39135ebc71a2922a811e9a3d86c8845d0fa84c1dce48d5d5440373e
    "$install" betterleaks "${betterleaks}_windows_x64.zip" 16a54819cfa171e42f71ff2814ae88c4bd6d29761b53d2c62b0d0b50f059b2f6
    ;;
*)
    echo "install-checkers: no pinned programs for $(uname -s) on $(uname -m)" >&2
    exit 1
    ;;
esac
