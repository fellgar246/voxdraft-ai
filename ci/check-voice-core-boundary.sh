#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

tree=$(cargo tree -p voice-core --prefix none --locked)
printf '%s\n' "$tree"

lines=$(printf '%s\n' "$tree" | awk 'NF { count++ } END { print count + 0 }')
if [ "$lines" -ne 1 ]; then
  echo "voice-core must stay free of crate dependencies" >&2
  exit 1
fi

if printf '%s\n' "$tree" | awk 'BEGIN { IGNORECASE = 1 } /tauri|aws-|whisper|objc|cocoa|reqwest|tokio|serde|bindgen/ { found = 1 } END { exit found ? 0 : 1 }'; then
  echo "voice-core dependency boundary violated" >&2
  exit 1
fi
