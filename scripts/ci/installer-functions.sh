#!/bin/bash
# Runs the release install script's own disk-image and zsh functions under /bin/sh, with stub commands as the only
# PATH, and checks what they run and say. Changes nothing outside a temporary folder; needs no build output.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

die() {
    printf 'installer-functions.sh: %s\n' "$*" >&2
    exit 1
}

[[ $# -le 1 ]] || { printf 'usage: installer-functions.sh [install-shellcue.sh.in]\n' >&2; exit 2; }
src="$(cd "$(dirname "$0")/../.." && pwd)"
template="${1:-$src/scripts/release/install-shellcue.sh.in}"
[[ -f "$template" ]] || die "$template is not a file"
[[ "$(tail -n 1 "$template")" == 'main "$@"' ]] || die "the last line of $template is not: main \"\$@\""

work="$(mktemp -d "${TMPDIR:-/tmp}/installer-functions.XXXXXX")"
trap 'rm -rf -- "$work"' EXIT
lib="$work/functions.sh"
sed '$d' "$template" > "$lib"
stubs="$work/stubs"
with_zsh="$work/with-zsh"
log="$work/calls"
mkdir -- "$stubs" "$with_zsh"

stub() {
    printf '#!/bin/sh\n%s\n' "$2" > "$stubs/$1"
    chmod 755 "$stubs/$1"
}
record='printf "%s" "${0##*/}" >> "$STUB_LOG"; for a in "$@"; do printf " [%s]" "$a" >> "$STUB_LOG"; done; printf "\n" >> "$STUB_LOG"'
stub sw_vers "$record"'; [ -z "$SW_VERS" ] || printf "%s\n" "$SW_VERS"'
stub hdiutil "$record"
stub diskutil "$record"
stub stat "$record"'; case "$3" in */mnt) printf "%s\n" "$MNT_DEV" ;; *) printf "1\n" ;; esac'
stub id "$record"'; printf "1000\n"'
stub getent "$record"'; [ -z "$GETENT_FAIL" ] || exit 2; printf "alex:x:1000:1000::/home/alex:%s\n" "$LOGIN"'
printf '#!/bin/sh\nexit 0\n' > "$with_zsh/zsh"
chmod 755 "$with_zsh/zsh"

failures=0
fail() {
    printf 'FAILED: %s\n' "$1"
    printf '  expected:\n%s\n' "$2" | sed 's/^/    | /'
    printf '  got:\n%s\n' "$3" | sed 's/^/    | /'
    failures=$((failures + 1))
}

# Runs the code in $1 with the template's functions loaded; prints what it said, then the stub calls, then its exit.
run() {
    local code="$1" rc out
    shift
    : > "$log"
    set +e
    out="$(env -i "$@" STUB_LOG="$log" /bin/sh -c '. "$1"; tmp="/w s"; asset=ShellCue.dmg; VERSION=1.2.3; '"$code" sh "$lib" 2>&1)"
    rc=$?
    set -e
    printf '%s' "$out"
    [[ -z "$out" ]] || printf '\n'
    cat -- "$log"
    printf 'exit %s' "$rc"
}

check() {
    local name="$1" want="$2" got
    shift 2
    got="$(run "$@")"
    if [[ "$got" == "$want" ]]; then
        printf 'ok: %s\n' "$name"
    else
        fail "$name" "$want" "$got"
    fi
}

hdiutil_attach='hdiutil [attach] [-readonly] [-nobrowse] [-noautoopen] [-mountpoint] [/w s/mnt] [/w s/ShellCue.dmg]'
diskutil_attach='diskutil [image] [attach] [--readOnly] [--nobrowse] [--mountPoint] [/w s/mnt] [/w s/ShellCue.dmg]'
stats='stat [-f] [%d] [/w s/mnt]
stat [-f] [%d] [/w s]'
for version in 26.4 13.0 '' abc; do
    case_="sw_vers '$version' (hdiutil)"
    env_=(PATH="$stubs" SW_VERS="$version" MNT_DEV=2)
    check "$case_: attach_image" "sw_vers [-productVersion]
$hdiutil_attach
exit 0" attach_image "${env_[@]}"
    check "$case_: detach_image" "sw_vers [-productVersion]
hdiutil [detach] [-quiet] [/w s/mnt]
exit 0" detach_image "${env_[@]}"
    check "$case_: detach_image force" "sw_vers [-productVersion]
hdiutil [detach] [-force] [-quiet] [/w s/mnt]
exit 0" 'detach_image force' "${env_[@]}"
done
for version in 27 27.0 28.1.2; do
    case_="sw_vers '$version' (diskutil)"
    env_=(PATH="$stubs" SW_VERS="$version")
    check "$case_: attach_image" "sw_vers [-productVersion]
$diskutil_attach
exit 0" attach_image "${env_[@]}" MNT_DEV=2
    check "$case_: detach_image, image mounted" "sw_vers [-productVersion]
$stats
diskutil [eject] [/w s/mnt]
exit 0" detach_image "${env_[@]}" MNT_DEV=2
    check "$case_: detach_image force, image mounted" "sw_vers [-productVersion]
$stats
diskutil [eject] [force] [/w s/mnt]
exit 0" 'detach_image force' "${env_[@]}" MNT_DEV=2
    check "$case_: detach_image, mount point on the startup disk" "sw_vers [-productVersion]
$stats
exit 0" detach_image "${env_[@]}" MNT_DEV=1
    check "$case_: detach_image force, mount point on the startup disk" "sw_vers [-productVersion]
$stats
exit 0" 'detach_image force' "${env_[@]}" MNT_DEV=1
done

zsh_run='zsh_state; zsh_notes; next_steps'
lookup='id [-u]
getent [passwd] [1000]'
works='ShellCue works in zsh only, not in bash or other shells.'
not_installing='This script does not install zsh or change your login shell; what to run is shown at the end.'
check "zsh present, login shell zsh" "$works
ShellCue 1.2.3 is installed. Next step, run:   shellcue setup
$lookup
exit 0" "$zsh_run" PATH="$stubs:$with_zsh" LOGIN=/usr/bin/zsh
check "zsh present, login shell bash" "$works
Your login shell is bash, so new terminals start bash.
$not_installing
ShellCue 1.2.3 is installed. Next steps:
  1. Make zsh your login shell:   chsh -s /usr/bin/zsh
  2. Log out and log in again, so that new terminals start zsh.
  3. Run:   shellcue setup
$lookup
exit 0" "$zsh_run" PATH="$stubs:$with_zsh" LOGIN=/bin/bash
check "zsh present, login shell nologin" "$works
ShellCue 1.2.3 is installed. Next step, run:   shellcue setup
$lookup
exit 0" "$zsh_run" PATH="$stubs:$with_zsh" LOGIN=/usr/sbin/nologin
check "zsh missing, login shell bash" "$works
zsh is not installed, and your login shell is bash.
$not_installing
ShellCue 1.2.3 is installed. Next steps:
  1. Install zsh:   sudo apt install zsh
  2. Make zsh your login shell:   chsh -s /usr/bin/zsh
  3. Log out and log in again, so that new terminals start zsh.
  4. Run:   shellcue setup
$lookup
exit 0" "$zsh_run" PATH="$stubs" LOGIN=/bin/bash
check "zsh missing, getent fails" "$works
zsh is not installed.
$not_installing
ShellCue 1.2.3 is installed. Next steps:
  1. Install zsh:   sudo apt install zsh
  2. Run:   shellcue setup
$lookup
exit 0" "$zsh_run" PATH="$stubs" GETENT_FAIL=1

[[ $failures -eq 0 ]] || die "$failures check(s) failed; see FAILED above"
printf -- '--> the install script'\''s disk-image and zsh functions run and say what they should\n'
