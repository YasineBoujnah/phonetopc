#!/usr/bin/env bash
set -euo pipefail

PORT="${1:-53317}"
MODE="${2:-reverse}"

if ! command -v adb >/dev/null 2>&1; then
  echo "Error: adb not found in PATH. Install Android platform-tools first." >&2
  exit 1
fi

echo "Checking connected Android devices..."
DEVICES=$(adb devices | awk 'NR>1 && $2=="device" {print $1}')
if [[ -z "${DEVICES}" ]]; then
  echo "Error: No authorized Android device found. Enable USB debugging and accept the prompt." >&2
  exit 1
fi

if [[ "${MODE}" == "forward" ]]; then
  adb forward "tcp:${PORT}" "tcp:${PORT}"
  echo "OK: adb forward tcp:${PORT} tcp:${PORT}"
else
  adb reverse "tcp:${PORT}" "tcp:${PORT}"
  echo "OK: adb reverse tcp:${PORT} tcp:${PORT}"
  echo "Phone can now connect directly to http://127.0.0.1:${PORT} (USB loopback mode)."
fi
