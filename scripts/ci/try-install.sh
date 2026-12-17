#!/bin/bash
# Installs a freshly built disk image or package through the rendered release install script, twice, as a user would,
# and checks that a tampered copy is refused. Changes the system, so it runs only on GitHub Actions runners.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

die() {
    printf 'try-install.sh: %s\n' "$*" >&2
    exit 1
}

[[ "${GITHUB_ACTIONS:-}" == true ]] || die "this script installs ShellCue system-wide; it runs only on GitHub Actions"
[[ $# -eq 1 ]] || { printf 'usage: try-install.sh <dmg-or-deb>\n' >&2; exit 2; }
given="$1"
[[ -f "$given" && ! -L "$given" ]] || die "$given is not a plain file"
src="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$src/Cargo.toml")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "cannot read the version from $src/Cargo.toml (got '$version')"
tag="v$version-rc.1"

dmg="ShellCue-$version-arm64.dmg"
deb_arm64="shellcue_${version}_arm64.deb"
deb_amd64="shellcue_${version}_amd64.deb"
case "$(uname -s)" in
    Darwin)
        asset="$dmg"
        program="/Applications/ShellCue.app/Contents/MacOS/shellcue"
        ;;
    Linux)
        asset="shellcue_${version}_$(dpkg --print-architecture).deb"
        program="shellcue"
        ;;
    *) die "unexpected system: $(uname -s)" ;;
esac

work="$(mktemp -d "${RUNNER_TEMP:?RUNNER_TEMP is not set; this script is for GitHub Actions}/try-install.XXXXXX")"
release="$work/release"
mkdir -- "$release"
cp -- "$given" "$release/$asset"
for f in "$dmg" "$deb_arm64" "$deb_amd64"; do
    [[ -e "$release/$f" ]] || printf 'placeholder for %s\n' "$f" > "$release/$f"
done
bash "$src/scripts/release/prepare.sh" "$tag" "$release"

cd "$release"
for run in 1 2; do
    printf -- '--> install run %s\n' "$run"
    sh install-shellcue.sh --yes --file "$asset"
    said="$("$program" --version)" || die "the installed program did not answer --version"
    printf '    the installed program says: %s\n' "${said:0:200}"
    [[ " $said " == *" $version "* ]] || die "the installed program did not report version $version"
done

installed_state() {
    if [[ "$(uname -s)" == Darwin ]]; then
        stat -f '%i %m %z' "$program" /Applications/ShellCue.app
    else
        dpkg-query -W -f='${Status} ${Version}\n' shellcue
    fi
}

printf -- '--> a tampered copy must be refused\n'
{ cat -- "$asset"; printf 'tampered'; } > "$work/tampered"
before="$(installed_state)"
set +e
out="$(sh install-shellcue.sh --yes --file "$work/tampered" 2>&1)"
rc=$?
set -e
printf '%s\n' "$out" | sed 's/^/      | /'
[[ $rc -ne 0 ]] || die "the install script accepted a tampered file"
[[ "$out" == *"REFUSED: the SHA-256"* ]] || die "the install script failed on the tampered file, but not with its SHA-256 refusal"
after="$(installed_state)"
[[ "$after" == "$before" ]] || die "the refused install changed the installed ShellCue: before '$before', after '$after'"
if [[ "$(uname -s)" == Linux ]]; then
    [[ "$after" == "install ok installed $version" ]] || die "the package is not installed at version $version after the refusal: $after"
fi
printf -- '--> the tampered copy was refused and the installed ShellCue is unchanged\n'

printf -- '--> version-of-tag.sh must refuse tags that do not name %s\n' "$version"
IFS=. read -r major minor patch <<< "$version"
for bad in "v$version-rc.0" "v$version-rc.01" "v$version-rc." "v$version-rc.1x" "$version" "v$major.$minor.$((patch + 1))"; do
    if bash "$src/scripts/release/version-of-tag.sh" "$bad"; then
        die "version-of-tag.sh accepted '$bad'"
    fi
done
printf -- '--> version-of-tag.sh refused every one\n'
