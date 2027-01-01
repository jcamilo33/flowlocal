#!/bin/bash
# Builds the release binary, assembles FlowLocal.app by hand (no tauri-cli),
# signs it with the local certificate and copies it to the applications folder.
#   scripts/install.sh [destination folder, default /Applications]
set -euo pipefail
cd "${FLOWLOCAL_REPO:-$(dirname "$0")/..}"
export PATH="$PATH:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-x86_64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

dest="${1:-/Applications}"
version="$(node -e 'process.stdout.write(require("./src-tauri/tauri.conf.json").version)')"
target="${CARGO_TARGET_DIR:-target}"
stage="$target/bundle/FlowLocal.app"
old="$target/bundle/previous-$(date +%s)"

cargo_args=(build --release -p flowlocal)
bin_path="$target/release/flowlocal"
if [ -n "${FLOWLOCAL_TARGET:-}" ]; then
  cargo_args+=(--target "$FLOWLOCAL_TARGET")
  bin_path="$target/$FLOWLOCAL_TARGET/release/flowlocal"
fi
cargo "${cargo_args[@]}"

mkdir -p "$target/bundle"
[ -e "$stage" ] && mv "$stage" "$old"
mkdir -p "$stage/Contents/MacOS" "$stage/Contents/Resources"
cp "$bin_path" "$stage/Contents/MacOS/flowlocal"
cp src-tauri/icons/icon.icns "$stage/Contents/Resources/icon.icns"
cat > "$stage/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>FlowLocal</string>
  <key>CFBundleDisplayName</key><string>FlowLocal</string>
  <key>CFBundleIdentifier</key><string>local.flowlocal.app</string>
  <key>CFBundleExecutable</key><string>flowlocal</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>FlowLocal ouve o microfone enquanto você dita e transcreve o áudio neste Mac.</string>
</dict>
</plist>
PLIST
plutil -lint "$stage/Contents/Info.plist" >/dev/null
# Same certificate every build: macOS keeps the app's grants across reinstalls.
scripts/signing.sh >/dev/null
codesign --force --sign "FlowLocal Local Signing" --identifier local.flowlocal.app "$stage"
codesign --verify --strict "$stage"

if [ -e "$dest/FlowLocal.app" ]; then
  if [ "$dest" = "/Applications" ] || [ "$dest" = "$HOME/Applications" ]; then
    pkill -x flowlocal 2>/dev/null || true
    i=0
    while pgrep -x flowlocal >/dev/null 2>&1 && [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done
    pkill -9 -x flowlocal 2>/dev/null || true
  fi
  mv "$dest/FlowLocal.app" "$old-installed"
fi
cp -R "$stage" "$dest/FlowLocal.app"
echo "installed $dest/FlowLocal.app (v$version)"
