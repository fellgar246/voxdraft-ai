#!/bin/sh
set -eu

fail=0

if [ "${CLASSIFY_RESULT:-}" != "success" ]; then
  echo "classification did not succeed (result=${CLASSIFY_RESULT:-missing})" >&2
  fail=1
fi

check_lane() {
  selected="$1"
  result="$2"
  name="$3"
  if [ "$selected" = "true" ] && [ "$result" != "success" ]; then
    echo "$name was selected but finished with '$result'" >&2
    fail=1
  fi
}

check_lane "${PATH_VALIDATION_SELECTED:-false}" "${PATH_VALIDATION_RESULT:-missing}" "path_validation"
check_lane "${UBUNTU_PORTABLE_SELECTED:-false}" "${UBUNTU_PORTABLE_RESULT:-missing}" "ubuntu_portable"
check_lane "${UBUNTU_UI_SELECTED:-false}" "${UBUNTU_UI_RESULT:-missing}" "ubuntu_ui"
check_lane "${MACOS_NATIVE_SELECTED:-false}" "${MACOS_NATIVE_RESULT:-missing}" "macos_native"

if [ "$fail" -ne 0 ]; then
  exit 1
fi

echo "aggregate passed"
