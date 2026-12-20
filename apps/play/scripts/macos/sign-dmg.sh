#!/bin/bash
set -euo pipefail

# Tauri's app-signing keychain goes away when the app build exits. Import
# only for these signatures, after both disk images are complete.
test "$#" -eq 2
scratch=$(mktemp -d "$RUNNER_TEMP/spellwake-sign.XXXXXX")
mkdir -p "$HOME/Library/Keychains"
keychain="$HOME/Library/Keychains/spellwake-dmg-$(openssl rand -hex 8).keychain-db"
cert="$scratch/identity.p12"
existing_keychains=()
while IFS= read -r line; do
  if [ -n "$line" ]; then
    existing_keychains+=("$line")
  fi
done < <(security list-keychain -d user | python3 -c 'import sys
for line in sys.stdin:
    cleaned = line.strip(" \t\r\n\"")
    if cleaned:
        print(cleaned)
')
cleanup() {
  if [ "${#existing_keychains[@]}" -gt 0 ]; then
    security list-keychain -d user -s "${existing_keychains[@]}" || true
  fi
  security delete-keychain "$keychain" || true
  rm -f "$cert"
  rmdir "$scratch" || true
}
trap cleanup EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security unlock-keychain -p "$password" "$keychain"
# Match tauri-macos-sign: strip ASCII whitespace before base64 decoding and pass
# an explicit format/type so macOS security accepts OpenSSL 3 PBES2/AES .p12
# archives as well as PEM bundles.
cert_format=$(python3 - "$cert" <<'PY'
import base64, os, pathlib, sys
raw = "".join(os.environ["APPLE_CERTIFICATE"].split())
data = base64.b64decode(raw, validate=True)
pathlib.Path(sys.argv[1]).write_bytes(data)
print("pemseq" if data.lstrip().startswith(b"-----BEGIN ") else "pkcs12")
PY
)
security import "$cert" -f "$cert_format" -t agg -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign -T /usr/bin/pkgbuild -T /usr/bin/productbuild -k "$keychain"
security set-keychain-settings -t 3600 -u "$keychain"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
if [ "${#existing_keychains[@]}" -gt 0 ]; then
  security list-keychain -d user -s "${existing_keychains[@]}" "$keychain"
else
  security list-keychain -d user -s "$keychain"
fi
security find-identity -v -p codesigning "$keychain" | tail -n 1
for image in "$@"; do
  codesign --force --keychain "$keychain" --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$image"
  codesign --verify --strict "$image"
done
