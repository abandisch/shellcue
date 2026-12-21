#!/bin/bash
# Writes each step's verdict and the counts the project tracks as floors to the job summary, from the logs step.sh kept.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

[[ $# -eq 1 ]] || { printf 'usage: summary.sh <title>\n' >&2; exit 2; }
title="$1"
logs="${RUNNER_TEMP:?RUNNER_TEMP is not set; this script is for GitHub Actions}/logs"
out="${GITHUB_STEP_SUMMARY:?GITHUB_STEP_SUMMARY is not set; this script is for GitHub Actions}"

# Log text comes from the build, so only lines of a fixed shape reach the summary.
verdict_of() {
    grep -E '^==> (ok|FAILED): [a-z-]+ \((exit [0-9]+, )?[0-9]+s\)$' "$1" | tail -n 1 || true
}

{
    printf '### %s\n\n' "$title"
    printf 'Commit `%s`\n\n' "$(git -C "$HOME/shellcue" rev-parse HEAD)"
    printf '```\n'
    for step in tools fetch web rust-check rust-test build specs sign-setup bundle assemble sign-import sign-packed; do
        [[ -f "$logs/$step.log" ]] || continue
        verdict="$(verdict_of "$logs/$step.log")"
        printf '%-11s %s\n' "$step" "${verdict:-no verdict line (the step did not finish)}"
    done
    if [[ -f "$logs/web.log" ]]; then
        tests="$(grep -E '^ *Tests +[A-Za-z0-9 |()]+$' "$logs/web.log" | tail -n 1 | sed 's/^ *Tests *//' || true)"
        printf 'web tests:  %s\n' "${tests:-not found}"
    fi
    if [[ -f "$logs/rust-check.log" ]]; then
        printf 'rust-check: %s warning lines\n' "$(grep -c '^warning' "$logs/rust-check.log" || true)"
    fi
    if [[ -f "$logs/rust-test.log" ]]; then
        awk '/^test result: / { p += $4; f += $6; i += $8 } END { printf "rust tests: %d passed, %d failed, %d ignored\n", p, f, i }' "$logs/rust-test.log"
    fi
    printf '```\n'
} >> "$out"
