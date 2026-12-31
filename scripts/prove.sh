#!/bin/bash
# Runs one proof and fails when it selects no test, so a renamed or missing
# test cannot pass as green.
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$PATH:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-x86_64-apple-darwin/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

kind="${1:?usage: prove.sh <core|engine|shell|ui|offline|build> [selector]}"
sel="${2:-}"

cargo_proof() {
  local out
  out="$(cargo test -q "$@" 2>&1)"
  local code=$?
  echo "$out" | tail -25
  [ $code -eq 0 ] || exit $code
  echo "$out" | grep -Eq 'test result: ok\. [1-9][0-9]* passed' || { echo "prove: selector matched no test"; exit 1; }
}

case "$kind" in
  core)   cargo_proof -p flowlocal-core --lib -- "$sel" ;;
  shell)  cargo_proof -p flowlocal -- "$sel" ;;
  engine) cargo_proof -p flowlocal-engine --release -- "${sel#tests::}" ;;
  ui)
    name="${sel#ui::}"
    if [ -z "$name" ]; then
      out="$(node --test ui/tests/*.test.mjs 2>&1)"; code=$?
      echo "$out" | tail -25
      [ $code -eq 0 ] || exit $code
      echo "$out" | grep -Eq '^ok [0-9]+ - ' || { echo "prove: selector matched no test"; exit 1; }
    else
      out="$(node --test --test-name-pattern="^${name//_/ }\$" ui/tests/*.test.mjs 2>&1)"; code=$?
      echo "$out" | tail -25
      [ $code -eq 0 ] || exit $code
      echo "$out" | grep -Eq "^ok [0-9]+ - ${name//_/ }\$" || { echo "prove: selector matched no test"; exit 1; }
    fi
    ;;
  offline) exec scripts/offline.sh ;;
  build)  cargo build --workspace -q && node --check ui/src/hub.js && node --check ui/src/flowbar.js && node --check ui/src/onboarding.js ;;
  *) echo "unknown proof kind: $kind"; exit 2 ;;
esac
