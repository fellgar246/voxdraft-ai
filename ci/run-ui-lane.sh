#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

if [ -f apps/desktop/package.json ]; then
  echo "apps/desktop/package.json exists; the UI lane is not configured in this revision" >&2
  exit 1
fi

if [ -d apps/desktop ]; then
  found=$(find apps/desktop -type f \( -name '*.ts' -o -name '*.tsx' -o -name '*.js' -o -name '*.jsx' \) | head -n 1 || true)
  if [ -n "$found" ]; then
    echo "UI source $found exists without a package" >&2
    exit 1
  fi
fi

echo "No desktop UI package is present in this revision."
