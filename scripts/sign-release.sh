#!/usr/bin/env bash
# Writes SHA256SUMS and its Ed25519 signature SHA256SUMS.sig for the files in a directory.
# MONITORLY_RELEASE_SIGNING_KEY holds the private key: 32 bytes, base64.
# The result is checked against apps/agent/release-key.pub, the key that installed agents trust.
set -euo pipefail
dir=${1:?usage: scripts/sign-release.sh DIRECTORY}
root=$(cd "$(dirname "$0")/.." && pwd)
: "${MONITORLY_RELEASE_SIGNING_KEY:?is not set}"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
umask 077
# Ed25519 keys in DER are a fixed prefix followed by the 32 bytes.
{ printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'
  printf '%s' "$MONITORLY_RELEASE_SIGNING_KEY" | openssl base64 -d -A; } >"$work/key.der"
{ printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'
  openssl base64 -d -A <"$root/apps/agent/release-key.pub"; } >"$work/pub.der"

cd "$dir"
rm -f SHA256SUMS SHA256SUMS.sig
sha256sum -- * >"$work/sums"
mv "$work/sums" SHA256SUMS
chmod 644 SHA256SUMS
openssl pkeyutl -sign -keyform DER -inkey "$work/key.der" -rawin -in SHA256SUMS -out "$work/sig"
openssl pkeyutl -verify -pubin -keyform DER -inkey "$work/pub.der" -rawin -in SHA256SUMS -sigfile "$work/sig"
openssl base64 -A <"$work/sig" >SHA256SUMS.sig
chmod 644 SHA256SUMS.sig
cat SHA256SUMS
