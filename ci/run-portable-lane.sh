#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

scope="${PORTABLE_SCOPE:-all}"

run_all() {
  cargo test --locked -p audio-engine -p speech-engine --no-default-features
  cargo test --locked -p cloud-policy
  cargo test --locked -p writing-engine --no-default-features
  cargo test --locked -p voice-core -p voxdraft-ci -p platform-macos
  ./ci/check-voice-core-boundary.sh
}

if [ "$scope" = "all" ]; then
  run_all
  exit 0
fi

if [ "$scope" = "none" ] || [ -z "$scope" ]; then
  echo "portable lane selected without a crate scope" >&2
  exit 1
fi

need_voice_core=0
need_audio=0
need_speech=0
need_cloud=0
need_writing=0
need_platform=0
need_ci=0

old_ifs=$IFS
IFS=,
for package in $scope; do
  case "$package" in
    voice-core) need_voice_core=1 ;;
    audio-engine) need_audio=1 ;;
    speech-engine) need_speech=1 ;;
    cloud-policy) need_cloud=1 ;;
    writing-engine) need_writing=1 ;;
    platform-macos) need_platform=1 ;;
    voxdraft-ci) need_ci=1 ;;
    *)
      echo "unknown portable package '$package'" >&2
      exit 1
      ;;
  esac
done
IFS=$old_ifs

if [ "$need_audio" -eq 1 ] && [ "$need_speech" -eq 1 ]; then
  cargo test --locked -p audio-engine -p speech-engine --no-default-features
elif [ "$need_audio" -eq 1 ]; then
  cargo test --locked -p audio-engine --no-default-features
elif [ "$need_speech" -eq 1 ]; then
  cargo test --locked -p speech-engine --no-default-features
fi

if [ "$need_cloud" -eq 1 ]; then
  cargo test --locked -p cloud-policy
fi

if [ "$need_writing" -eq 1 ]; then
  cargo test --locked -p writing-engine --no-default-features
fi

portable_rest=""
if [ "$need_voice_core" -eq 1 ]; then
  portable_rest="$portable_rest -p voice-core"
fi
if [ "$need_ci" -eq 1 ]; then
  portable_rest="$portable_rest -p voxdraft-ci"
fi
if [ "$need_platform" -eq 1 ]; then
  portable_rest="$portable_rest -p platform-macos"
fi
if [ -n "$portable_rest" ]; then
  # shellcheck disable=SC2086
  cargo test --locked $portable_rest
fi

if [ "$need_voice_core" -eq 1 ]; then
  ./ci/check-voice-core-boundary.sh
fi
