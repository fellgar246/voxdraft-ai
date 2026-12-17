#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

if [ -f apps/desktop/package.json ]; then
  if ! command -v npm >/dev/null 2>&1; then
    echo "npm is required for the desktop UI lane" >&2
    exit 1
  fi
  npm ci --prefix apps/desktop
  npm --prefix apps/desktop run typecheck
  npm --prefix apps/desktop run test:ci
  exit 0
fi

if [ -d apps/desktop ]; then
  found=$(find apps/desktop -type f \( -name '*.ts' -o -name '*.tsx' -o -name '*.js' -o -name '*.jsx' \) | head -n 1 || true)
  if [ -n "$found" ]; then
    echo "UI source $found exists without a package" >&2
    exit 1
  fi
fi

echo "No desktop UI package is present in this revision."
