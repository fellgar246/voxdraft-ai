#!/bin/sh
set -eu

if [ "${CI:-}" = "true" ]; then
  echo "packaging is a manual release step" >&2
  exit 1
fi

root=$(CDPATH= cd -- "$(dirname "$0")/../../.." && pwd)
desktop="$root/apps/desktop"

cd "$desktop"

if [ ! -x node_modules/.bin/tauri ]; then
  echo "the Tauri CLI is required for a local bundle" >&2
  exit 1
fi

npm run build
./node_modules/.bin/tauri build --bundles app

bundle=""
for candidate in \
  "${CARGO_TARGET_DIR:-}/release/bundle/macos/VoxDraft.app" \
  "$root/target/release/bundle/macos/VoxDraft.app" \
  "$desktop/src-tauri/target/release/bundle/macos/VoxDraft.app"
do
  if [ -n "$candidate" ] && [ -d "$candidate" ]; then
    bundle="$candidate"
    break
  fi
done

if [ -z "$bundle" ]; then
  echo "the macOS bundle was not produced" >&2
  exit 1
fi

"$desktop/src-tauri/inspect-bundle.sh" "$bundle"
echo "local bundle ready for inspection: $bundle"
echo "signing, notarisation, and the physical pilot stay pending"
