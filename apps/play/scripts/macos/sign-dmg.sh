#!/bin/bash
set -euo pipefail

# Tauri's app-signing keychain goes away when the app build exits. Import
# only for these signatures, after both disk images are complete.
test "$#" -eq 2
scratch=$(mktemp -d "$RUNNER_TEMP/spellwake-sign.XXXXXX")
keychain="$scratch/installer.keychain-db"
cert="$scratch/identity.p12"
cleanup() {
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
security import "$cert" -f "$cert_format" -t agg -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-keychain-settings -t 3600 -u "$keychain"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
for image in "$@"; do
  codesign --keychain "$keychain" --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$image"
  codesign --verify --strict "$image"
done
