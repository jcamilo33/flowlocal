#!/bin/bash
# Proves the app cannot reach the network: no HTTP client or network/update
# plugin in the dependency tree, a CSP limited to self and ipc, and a core
# crate free of UI, audio and model dependencies.
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-x86_64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

fail=0
no() { echo "offline: $1"; fail=1; }

tree="$(cargo tree -p flowlocal -e normal,build --prefix none 2>/dev/null | awk '{print $1}' | sort -u)"
[ -n "$tree" ] || { echo "offline: cargo tree returned nothing"; exit 1; }

for crate in reqwest ureq hyper hyper-util curl curl-sys isahc surf attohttpc h2 \
  tauri-plugin-http tauri-plugin-updater tauri-plugin-websocket tauri-plugin-upload \
  tokio-tungstenite tungstenite native-tls openssl rustls; do
  echo "$tree" | grep -qx "$crate" && no "network crate in the tree: $crate"
done

csp="$(node -e 'const c=require("./src-tauri/tauri.conf.json");process.stdout.write(c.app.security.csp||"")')"
[ -n "$csp" ] || no "no CSP in tauri.conf.json"
node -e '
const allowed = new Set(["\x27self\x27", "ipc:", "http://ipc.localhost"]);
const bad = process.argv[1].split(";").flatMap(d => d.trim().split(/\s+/).slice(1)).filter(s => !allowed.has(s));
if (bad.length) { console.log("offline: CSP allows " + bad.join(" ")); process.exit(1); }
' "$csp" || fail=1

core="$(cargo tree -p flowlocal-core -e normal --prefix none 2>/dev/null | awk '{print $1}' | sort -u)"
[ -n "$core" ] || no "cargo tree for the core returned nothing"
for crate in tauri wry tao cpal whisper-rs objc2; do
  echo "$core" | grep -qx "$crate" && no "core depends on $crate"
done

if grep -REn "https?://" ui/src --include='*.html' --include='*.css' --include='*.js' | grep -v "www.w3.org" | grep -q .; then
  no "remote URL in ui/src"
fi

[ $fail -eq 0 ] && echo "ok 1 - deps::no_network"
exit $fail
