#!/bin/bash
set -euo pipefail

# Tauri's app-signing keychain goes away when the app build exits. Import
# only for these signatures, after both disk images are complete.
test "$#" -eq 2
scratch=$(mktemp -d "$RUNNER_TEMP/spellwake-sign.XXXXXX")
keychain="$scratch/installer.keychain-db"
cleanup() {
  security delete-keychain "$keychain" || true
  rm -f "$scratch/identity.p12"
  rmdir "$scratch" || true
}
trap cleanup EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security unlock-keychain -p "$password" "$keychain"
printf '%s' "$APPLE_CERTIFICATE" | base64 -D > "$scratch/identity.p12"
security import "$scratch/identity.p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
for image in "$@"; do
  codesign --keychain "$keychain" --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$image"
  codesign --verify --strict "$image"
done
