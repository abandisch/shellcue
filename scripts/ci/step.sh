#!/bin/bash
# Runs one step of a build VM's guest script on a GitHub Actions runner and keeps its output for summary.sh.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

usage="usage: step.sh <linux|macos> <step>"
[[ $# -eq 2 ]] || { printf '%s\n' "$usage" >&2; exit 2; }
case "$1" in
    linux) guest="guest.sh" ;;
    macos) guest="mac-guest.sh" ;;
    *) printf '%s\n' "$usage" >&2; exit 2 ;;
esac
step="$2"
case "$step" in
    ''|*[!a-z-]*) printf '%s\n' "$usage" >&2; exit 2 ;;
esac

logs="${RUNNER_TEMP:?RUNNER_TEMP is not set; this script is for GitHub Actions}/logs"
mkdir -p -- "$logs"
bash "$HOME/shellcue/scripts/vm/$guest" "$step" 2>&1 | tee "$logs/$step.log"
