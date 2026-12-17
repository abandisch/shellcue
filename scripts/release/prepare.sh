#!/bin/bash
# Renders install-shellcue.sh and notes.md for a release from the three release files in <folder>.
# Runs on macOS (/bin/bash 3.2) and Linux.

set -euo pipefail

die() {
    printf 'prepare.sh: %s\n' "$*" >&2
    exit 1
}

[[ $# -eq 2 ]] || { printf 'usage: prepare.sh <tag> <folder>\n' >&2; exit 2; }
tag="$1"
dir="$2"
here="$(cd "$(dirname "$0")" && pwd)"
umask 022

tag_re='^v[0-9]+\.[0-9]+\.[0-9]+(-rc\.[1-9][0-9]*)?$'
version_re='^[0-9]+\.[0-9]+\.[0-9]+$'
hex_re='^[0-9a-f]{64}$'
fingerprint_re='^([0-9A-F]{2}:){31}[0-9A-F]{2}$'

[[ "$tag" =~ $tag_re ]] || die "'$tag' is not a release tag of the form vX.Y.Z or vX.Y.Z-rc.N"
version="$(bash "$here/version-of-tag.sh" "$tag")"
[[ "$version" =~ $version_re ]] || die "version-of-tag.sh printed '$version'"
[[ -d "$dir" && ! -L "$dir" ]] || die "$dir is not a folder"

dmg="ShellCue-$version-arm64.dmg"
deb_arm64="shellcue_${version}_arm64.deb"
deb_amd64="shellcue_${version}_amd64.deb"
held="$(cd "$dir" && find . -mindepth 1 -maxdepth 1 | LC_ALL=C sort | tr '\n' ' ')"
want="$(printf './%s\n' "$dmg" "$deb_amd64" "$deb_arm64" | LC_ALL=C sort | tr '\n' ' ')"
[[ "$held" == "$want" ]] || die "$dir must hold exactly $dmg, $deb_arm64 and $deb_amd64; it holds: $held"
for f in "$dmg" "$deb_arm64" "$deb_amd64"; do
    [[ -f "$dir/$f" && ! -L "$dir/$f" ]] || die "$dir/$f is not a plain file"
done

sha256_of() {
    local out
    if command -v sha256sum >/dev/null 2>&1; then
        out="$(sha256sum -- "$1")"
    else
        out="$(shasum -a 256 -- "$1")"
    fi
    out="${out%% *}"
    [[ "$out" =~ $hex_re ]] || die "cannot compute the SHA-256 of $1"
    printf '%s' "$out"
}

sum_dmg="$(sha256_of "$dir/$dmg")"
sum_arm64="$(sha256_of "$dir/$deb_arm64")"
sum_amd64="$(sha256_of "$dir/$deb_amd64")"

script="$dir/install-shellcue.sh"
sed -e "s/@TAG@/$tag/g" -e "s/@VERSION@/$version/g" -e "s/@DMG_SHA256@/$sum_dmg/g" \
    -e "s/@DEB_ARM64_SHA256@/$sum_arm64/g" -e "s/@DEB_AMD64_SHA256@/$sum_amd64/g" \
    "$here/install-shellcue.sh.in" > "$script"
if grep -nE '@[A-Z][A-Z0-9_]*@' "$script" >&2; then
    die "placeholders are left in $script"
fi
sh -n "$script" || die "$script does not parse"
sum_script="$(sha256_of "$script")"

fingerprint=''
cert="$here/certificate.pem"
if [[ -f "$cert" ]]; then
    fingerprint="$(openssl x509 -in "$cert" -noout -fingerprint -sha256)"
    fingerprint="${fingerprint#*=}"
    [[ "$fingerprint" =~ $fingerprint_re ]] || die "cannot read the SHA-256 fingerprint of $cert"
fi

url="https://github.com/abandisch/shellcue/releases/download/$tag"
{
    printf 'ShellCue %s: IDE-style completions in your terminal, in zsh only (on macOS and on Linux), running locally with no account, no telemetry and no AI.\n\n' "$version"
    printf '## Install\n\n'
    printf 'macOS on Apple Silicon, in Terminal:\n\n'
    printf '```\ncurl -fsSLO %s/install-shellcue.sh && echo "%s  install-shellcue.sh" | shasum -a 256 -c && sh install-shellcue.sh\n```\n\n' "$url" "$sum_script"
    printf 'Linux (Debian or Ubuntu, arm64 or amd64), experimental:\n\n'
    printf '```\nwget -qO install-shellcue.sh %s/install-shellcue.sh && echo "%s  install-shellcue.sh" | sha256sum -c && sh install-shellcue.sh\n```\n\n' "$url" "$sum_script"
    printf 'The command downloads the install script, checks its SHA-256 and runs it. The script says what it will do and asks before it downloads or changes anything, and it checks the SHA-256 of the file it installs.\n\n'
    printf 'To update, run the command of the newest release.\n\n'
    printf '## SHA-256\n\n```\n'
    printf '%s  %s\n' "$sum_script" install-shellcue.sh "$sum_dmg" "$dmg" "$sum_arm64" "$deb_arm64" "$sum_amd64" "$deb_amd64"
    printf '```\n\n'
    printf '## macOS\n\n'
    if [[ -n "$fingerprint" ]]; then
        printf "The app is signed with the project's own self-signed certificate, SHA-256 fingerprint \`%s\`. It is not notarised by Apple.\n\n" "$fingerprint"
    else
        printf "The app is signed with the project's own self-signed certificate. It is not notarised by Apple.\n\n"
    fi
    printf '## Linux\n\n'
    printf 'Linux support is experimental. ShellCue needs zsh on Linux as on macOS, and Ubuntu starts bash unless you change that: if you have not already, install zsh, make it your login shell, and log out and log in; then run `shellcue setup`. The arm64 package has been used on a desktop only in two virtual machines. The amd64 package was built and unit-tested on GitHub, but has never been run on a desktop. See "Linux status" in the README.\n'
} > "$dir/notes.md"

printf 'prepared %s and %s\n' "$script" "$dir/notes.md"
printf 'install-shellcue.sh sha256 %s\n' "$sum_script"
