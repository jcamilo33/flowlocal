#!/bin/bash
# Creates, once, a self-signed code signing certificate in a keychain of its
# own, and prints the keychain path. Signing every build with the same
# certificate keeps the app's identity stable, so macOS keeps the
# Accessibility and Microphone grants across reinstalls (an ad hoc signature
# changes with every build and loses them).
#   scripts/signing.sh   ->  prints the keychain path, unlocked
set -euo pipefail
dir="$HOME/Library/Application Support/FlowLocal/signing"
keychain="$dir/flowlocal-signing.keychain-db"
name="FlowLocal Local Signing"

mkdir -p "$dir"
chmod 700 "$dir"
if [ ! -f "$dir/password" ]; then
  (umask 077; /usr/bin/openssl rand -hex 24 > "$dir/password")
fi
password="$(cat "$dir/password")"

if [ ! -f "$keychain" ]; then
  work="$(mktemp -d)"
  cat > "$work/cert.conf" <<CONF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CONF
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 \
    -keyout "$work/key.pem" -out "$work/cert.pem" -config "$work/cert.conf" 2>/dev/null
  /usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
    -name "$name" -out "$work/identity.p12" -passout "pass:$password"
  security create-keychain -p "$password" "$keychain"
  security set-keychain-settings "$keychain"
  security unlock-keychain -p "$password" "$keychain"
  security import "$work/identity.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
  mv "$work" "$dir/created-$(date +%s)"
  # only the certificate is kept outside the keychain; the loose key goes away
  : > "$dir"/created-*/key.pem
  : > "$dir"/created-*/identity.p12
fi
security unlock-keychain -p "$password" "$keychain"

# codesign only finds identities in keychains on the user's list: add this
# one after the ones already there, once.
listed=()
while IFS= read -r line; do
  line="${line#"${line%%[![:space:]]*}"}"
  line="${line#\"}"
  listed+=("${line%\"}")
done < <(security list-keychains -d user)
found=no
for item in "${listed[@]}"; do
  [ "$item" = "$keychain" ] && found=yes
done
if [ "$found" = no ] && [ "${#listed[@]}" -gt 0 ]; then
  security list-keychains -d user -s "${listed[@]}" "$keychain"
fi
echo "$keychain"
