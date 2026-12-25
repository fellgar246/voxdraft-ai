#!/bin/sh
set -eu

if [ "${CI:-}" = "true" ]; then
  echo "distribution checks are a manual release step" >&2
  exit 1
fi

bundle="${1:-}"
if [ -z "$bundle" ] || [ ! -d "$bundle" ]; then
  echo "usage: check-distribution.sh path/to/VoxDraft.app" >&2
  exit 1
fi

root=$(CDPATH= cd -- "$(dirname "$0")/../../.." && pwd)
"$root/apps/desktop/src-tauri/inspect-bundle.sh" "$bundle"

identity_list=$(security find-identity -v -p codesigning 2>/dev/null || true)
developer_id_present=false
case "$identity_list" in
  *"Developer ID Application"*) developer_id_present=true ;;
esac

codesign_info=$(codesign -dv --verbose=2 "$bundle" 2>&1 || true)
verify_ok=false
if codesign --verify --deep --strict "$bundle" >/dev/null 2>&1; then
  verify_ok=true
fi

if [ "$developer_id_present" != "true" ]; then
  echo "distribution requires a Developer ID identity" >&2
  exit 1
fi

case "$codesign_info" in
  *"Developer ID Application"*) ;;
  *)
    echo "distribution requires a Developer ID Application signature" >&2
    exit 1
    ;;
esac

if [ "$verify_ok" != "true" ]; then
  echo "distribution requires a verified signature" >&2
  exit 1
fi

echo "signed distribution artefact verified: $bundle"
echo "notarisation and publication stay pending"
