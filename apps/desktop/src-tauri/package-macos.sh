#!/bin/sh
set -eu

if [ "${CI:-}" = "true" ]; then
  echo "packaging is a manual release step" >&2
  exit 1
fi

root=$(CDPATH= cd -- "$(dirname "$0")/../../.." && pwd)
desktop="$root/apps/desktop"

# whisper.cpp needs a working macOS SDK. Prefer the Xcode SDK when the default
# xcrun path resolves to a Command Line Tools SDK that cannot link.
if [ -z "${SDKROOT:-}" ]; then
  sdk=$(xcrun --sdk macosx --show-sdk-path 2>/dev/null || true)
  if [ -n "$sdk" ] && [ -d "$sdk" ]; then
    SDKROOT="$sdk"
    export SDKROOT
  fi
fi

cd "$desktop"

if [ ! -x node_modules/.bin/tauri ]; then
  echo "the Tauri CLI is required for a local bundle" >&2
  exit 1
fi

# macOS ties the microphone and Accessibility grants to the signature. An ad-hoc
# signature changes with every build. A certificate made on this Mac does not, so
# use it when it exists. It is not trusted, so list it without the validity filter.
local_identity="VoxDraft Local Signing"
if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
  matches=$(security find-identity -p codesigning 2>/dev/null |
    sed -n '1,/identities found/p' | grep -cF "\"$local_identity\"" || true)
  if [ "$matches" -gt 1 ]; then
    echo "more than one certificate is named $local_identity; keep only one" >&2
    exit 1
  fi
  if [ "$matches" -eq 1 ]; then
    APPLE_SIGNING_IDENTITY="$local_identity"
    export APPLE_SIGNING_IDENTITY
  fi
fi
echo "signing identity: ${APPLE_SIGNING_IDENTITY:-ad-hoc}"

npm run build
./node_modules/.bin/tauri build --bundles app

bundle=""
if [ -n "${CARGO_TARGET_DIR:-}" ] && [ -d "${CARGO_TARGET_DIR}/release/bundle/macos/VoxDraft.app" ]; then
  bundle="${CARGO_TARGET_DIR}/release/bundle/macos/VoxDraft.app"
elif [ -d "$root/target/release/bundle/macos/VoxDraft.app" ]; then
  bundle="$root/target/release/bundle/macos/VoxDraft.app"
elif [ -d "$desktop/src-tauri/target/release/bundle/macos/VoxDraft.app" ]; then
  bundle="$desktop/src-tauri/target/release/bundle/macos/VoxDraft.app"
fi

if [ -z "$bundle" ]; then
  echo "the macOS bundle was not produced" >&2
  exit 1
fi

"$desktop/src-tauri/inspect-bundle.sh" "$bundle"

# A requirement that names the code hash belongs to one build only.
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ] && [ "$APPLE_SIGNING_IDENTITY" != "-" ]; then
  requirement=$(codesign -d -r- "$bundle" 2>/dev/null || true)
  case "$requirement" in
    *cdhash* | "")
      echo "the bundle was not signed with $APPLE_SIGNING_IDENTITY" >&2
      exit 1
      ;;
  esac
fi

echo "local bundle ready for inspection: $bundle"
echo "this package is for local use on this Mac"
echo "Developer ID signing, notarisation, distribution, and the physical pilot stay pending"
