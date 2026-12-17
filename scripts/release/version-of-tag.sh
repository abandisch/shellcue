#!/bin/bash
# Prints the x.y.z version a release tag names: v<version> or v<version>-rc.N, where <version> is the one in Cargo.toml.
# Runs on macOS (/bin/bash 3.2) and Linux.

set -euo pipefail

die() {
    printf 'version-of-tag.sh: %s\n' "$*" >&2
    exit 1
}

[[ $# -eq 1 ]] || { printf 'usage: version-of-tag.sh <tag>\n' >&2; exit 2; }
tag="$1"
root="$(cd "$(dirname "$0")/../.." && pwd)"
version_re='^[0-9]+\.[0-9]+\.[0-9]+$'
rc_re='^[1-9][0-9]*$'
version="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml")"
[[ "$version" =~ $version_re ]] || die "cannot read a plain x.y.z version from [workspace.package] in $root/Cargo.toml (got '$version')"

next="Delete the tag '$tag' (locally and on GitHub). Then either tag v$version or v$version-rc.N, or first change the version in Cargo.toml through a pull request and tag after it is merged"
case "$tag" in
    "v$version") ;;
    "v$version-rc."*)
        [[ "${tag#"v$version-rc."}" =~ $rc_re ]] || die "tag '$tag': the number after -rc. must be 1 or more, without a leading zero. $next"
        ;;
    *) die "tag '$tag' is neither v$version nor v$version-rc.N; $version is the version in Cargo.toml. $next" ;;
esac
printf '%s\n' "$version"
