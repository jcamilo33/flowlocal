#!/bin/bash
# FlowLocal installer for another Mac. Download it, then run it:
#   cd ~/Downloads && curl -fsSLO https://github.com/__RELEASES_REPO__/releases/latest/download/install.sh && bash install.sh
# It installs the app, downloads the speech model (about 1.6 GB, once) and
# opens FlowLocal. Nothing about the person who built it comes along.
set -euo pipefail

VERSION="__VERSION__"
APP_URL="__APP_URL__"
APP_SHA256="__APP_SHA256__"
APP_URL_X86_64="__APP_URL_X86_64__"
APP_SHA256_X86_64="__APP_SHA256_X86_64__"
MODEL_URL="https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin"
MODEL_SHA256="1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69"
MODEL_BYTES=1624555275

data="$HOME/Library/Application Support/FlowLocal"
model="$data/ggml-large-v3-turbo.bin"

say() { printf '\033[1m==> %s\033[0m\n' "$*"; }
fail() { printf '\033[31mFlowLocal: %s\033[0m\n' "$*" >&2; exit 1; }
sha() { shasum -a 256 "$1" | cut -d' ' -f1; }

[ "$(uname -s)" = Darwin ] || fail "only macOS is supported."
arch="$(uname -m)"
case "$arch" in
  arm64)
    SELECTED_URL="$APP_URL"
    SELECTED_SHA256="$APP_SHA256"
    ;;
  x86_64)
    SELECTED_URL="$APP_URL_X86_64"
    SELECTED_SHA256="$APP_SHA256_X86_64"
    ;;
  *)
    fail "unsupported Mac architecture: $arch."
    ;;
esac
if [ -z "$SELECTED_URL" ] || [ -z "$SELECTED_SHA256" ]; then
  fail "no prebuilt $arch binary was attached to FlowLocal $VERSION; on Intel Macs, build from source with scripts/install.sh."
fi
major="$(sw_vers -productVersion | cut -d. -f1)"
[ "$major" -ge 12 ] || fail "macOS 12 or newer is required (this Mac has $(sw_vers -productVersion))."

mkdir -p "$data"

if [ -f "$model" ] && [ "$(stat -f%z "$model")" = "$MODEL_BYTES" ]; then
  say "Speech model already installed"
else
  free_kb="$(df -k "$data" | awk 'NR==2 {print $4}')"
  [ "$free_kb" -gt $((MODEL_BYTES / 1024 + 300000)) ] || fail "not enough free disk space: the speech model needs about 1.7 GB."
  say "Downloading the speech model (1.6 GB, only this once)"
  # -C - resumes a download that was interrupted
  curl -fL --retry 3 -C - --progress-bar -o "$model.part" "$MODEL_URL"
  say "Checking the speech model"
  [ "$(sha "$model.part")" = "$MODEL_SHA256" ] || { rm -f "$model.part"; fail "the model download is damaged; run the command again."; }
  mv "$model.part" "$model"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
say "Downloading FlowLocal $VERSION"
curl -fsSL --retry 3 -o "$work/FlowLocal.zip" "$SELECTED_URL"
[ "$(sha "$work/FlowLocal.zip")" = "$SELECTED_SHA256" ] || fail "the app download is damaged; run the command again."
ditto -x -k "$work/FlowLocal.zip" "$work"
codesign --verify --strict "$work/FlowLocal.app" || fail "the app signature is invalid."

apps="/Applications"
[ -w "$apps" ] || { apps="$HOME/Applications"; mkdir -p "$apps"; }
pkill -x flowlocal 2>/dev/null || true
i=0
while pgrep -x flowlocal >/dev/null 2>&1 && [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done
pkill -9 -x flowlocal 2>/dev/null || true
rm -rf "$apps/FlowLocal.app"
ditto "$work/FlowLocal.app" "$apps/FlowLocal.app"
xattr -dr com.apple.quarantine "$apps/FlowLocal.app" 2>/dev/null || true

say "FlowLocal is installed in $apps"
open "$apps/FlowLocal.app"
cat <<'NEXT'

Next steps:
  1. Allow FlowLocal to use the Microphone when macOS asks.
  2. Allow Accessibility: System Settings > Privacy & Security > Accessibility,
     turn FlowLocal on (FlowLocal shows a button that opens this page).
  3. Hold fn, speak, release. The text is pasted where your cursor is.

Everything stays on this Mac: no account, no internet after this install.
NEXT
