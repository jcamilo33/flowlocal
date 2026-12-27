#!/bin/bash
# Builds the FlowLocal.app handed to other Macs and its installer:
#   dist/FlowLocal-<version>.zip  and  dist/install.sh
#   scripts/package.sh [owner/releases-repo, default jcamilo33/flowlocal-releases]
# The build runs in target/dist with this machine's home folder stripped from
# the binary, so the app carries no user name, and it is signed with the same
# certificate as local installs.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-x86_64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

repo="${1:-jcamilo33/flowlocal-releases}"
arch="${FLOWLOCAL_ARCH:-$(uname -m)}"
version="$(node -e 'process.stdout.write(require("./src-tauri/tauri.conf.json").version)')"
export CARGO_TARGET_DIR="$PWD/target/dist"
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
export CFLAGS="-ffile-prefix-map=$HOME=/build"
export CXXFLAGS="$CFLAGS"

case "$arch" in
  arm64)
    zip="dist/FlowLocal-$version.zip"
    ;;
  x86_64)
    zip="dist/FlowLocal-$version-x86_64.zip"
    [ "$(uname -m)" = x86_64 ] || export FLOWLOCAL_TARGET="${FLOWLOCAL_TARGET:-x86_64-apple-darwin}"
    ;;
  *)
    echo "package: unsupported arch: $arch" >&2
    exit 1
    ;;
esac

mkdir -p "$CARGO_TARGET_DIR/out" dist
find dist -maxdepth 1 -name 'FlowLocal-*.zip' ! -name "FlowLocal-$version*.zip" -delete
rm -rf "$CARGO_TARGET_DIR/out/FlowLocal.app" "$zip"
scripts/install.sh "$CARGO_TARGET_DIR/out" >/dev/null
app="$CARGO_TARGET_DIR/out/FlowLocal.app"

user="$(basename "$HOME")"
if strings "$app/Contents/MacOS/flowlocal" | grep -q "$user"; then
  echo "package: the binary still mentions $user" >&2
  exit 1
fi

ditto -c -k --keepParent "$app" "$zip"
sum="$(shasum -a 256 "$zip" | cut -d' ' -f1)"

zip_arm="dist/FlowLocal-$version.zip"
zip_x86="dist/FlowLocal-$version-x86_64.zip"
url_arm=""
sum_arm=""
url_x86=""
sum_x86=""
if [ -f "$zip_arm" ]; then
  url_arm="https://github.com/$repo/releases/download/v\${VERSION}/FlowLocal-\${VERSION}.zip"
  sum_arm="$(shasum -a 256 "$zip_arm" | cut -d' ' -f1)"
fi
if [ -f "$zip_x86" ]; then
  url_x86="https://github.com/$repo/releases/download/v\${VERSION}/FlowLocal-\${VERSION}-x86_64.zip"
  sum_x86="$(shasum -a 256 "$zip_x86" | cut -d' ' -f1)"
fi

sed -e "s|__RELEASES_REPO__|$repo|g" \
  -e "s|__VERSION__|$version|g" \
  -e "s|__APP_URL__|$url_arm|g" \
  -e "s|__APP_SHA256__|$sum_arm|g" \
  -e "s|__APP_URL_X86_64__|$url_x86|g" \
  -e "s|__APP_SHA256_X86_64__|$sum_x86|g" \
  scripts/get.sh > dist/install.sh
bash -n dist/install.sh
echo "$zip ($sum)"
echo "dist/install.sh"
