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
echo "local bundle ready for inspection: $bundle"
echo "this ad-hoc package is for local use on this Mac"
echo "signing, notarisation, distribution, and the physical pilot stay pending"
