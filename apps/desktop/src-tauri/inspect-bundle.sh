#!/bin/sh
set -eu

bundle="${1:-}"
if [ -z "$bundle" ] || [ ! -d "$bundle" ]; then
  echo "usage: inspect-bundle.sh path/to/VoxDraft.app" >&2
  exit 1
fi

fail=0

forbid() {
  echo "$1" >&2
  fail=1
}

if [ ! -f "$bundle/Contents/Info.plist" ]; then
  forbid "bundle is missing Info.plist"
fi

if ! grep -q "NSMicrophoneUsageDescription" "$bundle/Contents/Info.plist"; then
  forbid "bundle is missing the microphone usage description"
fi

found=$(find "$bundle" \( \
  -iname '*.ggml' -o \
  -iname '*ggml*.bin' -o \
  -iname '*.aws' -o \
  -iname 'credentials' -o \
  -iname '.env' -o \
  -iname '*.pem' -o \
  -iname 'cloud-foundation.txt' \
\) | head -n 1 || true)

if [ -n "$found" ]; then
  forbid "bundle contains a forbidden file: $found"
fi

if find "$bundle" -type f -print | grep -Eiq 'aws_secret|AKIA[0-9A-Z]{16}'; then
  forbid "bundle content looks like a credential"
fi

# A linker signature covers only the executable. macOS then sees a damaged bundle
# with another identifier, and its permissions do not attach to VoxDraft.
if ! codesign --verify --strict "$bundle"; then
  forbid "bundle signature is not complete"
fi

if ! codesign -dv "$bundle" 2>&1 | grep -qx "Identifier=com.voxdraft.desktop"; then
  forbid "bundle signature has another identifier"
fi

if [ "$fail" -ne 0 ]; then
  exit 1
fi

echo "bundle inspection ok"
