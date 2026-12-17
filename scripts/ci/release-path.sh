#!/bin/bash
# Proves the release path on a macOS runner: a throwaway identity from the real key script, sign-import, sign-packed,
# then the release install script; and that the refusals on the way refuse for the right reason. Nothing is pushed.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

die() {
    printf 'release-path.sh: %s\n' "$*" >&2
    exit 1
}

[[ "${GITHUB_ACTIONS:-}" == true ]] || die "this script deletes ~/shellcue-signing; it runs only on GitHub Actions"
[[ -n "${RUNNER_TEMP:-}" ]] || die "RUNNER_TEMP is not set; this script is for GitHub Actions"
[[ $# -eq 0 ]] || { printf 'usage: release-path.sh\n' >&2; exit 2; }
src="$HOME/shellcue"
guest="$src/scripts/vm/mac-guest.sh"
key="$RUNNER_TEMP/throwaway-key"
other_key="$RUNNER_TEMP/throwaway-key-other"
tar_path="$src/build/unsigned/ShellCue-unsigned.tar"
dmg="$src/build/macos/ShellCue.dmg"
hostile="$RUNNER_TEMP/hostile"

# Passes only when the command fails and its output holds the expected text; the output stays in the log.
must_refuse() {
    local want="$1" out rc
    shift
    set +e
    out="$("$@" 2>&1)"
    rc=$?
    set -e
    printf '%s\n' "$out" | sed 's/^/      | /'
    [[ $rc -ne 0 ]] || die "expected a refusal with '$want', but it succeeded: $*"
    [[ "$out" == *"$want"* ]] || die "it failed (exit $rc), but its output does not hold '$want': $*"
    printf -- '--> refused as expected (%s): %s\n' "$want" "$*"
}

rm -rf -- "$HOME/shellcue-signing"
bash "$src/scripts/release/make-signing-key.sh" "$key" | tee "$RUNNER_TEMP/make-signing-key.out"
held="$(cd "$key" && find . -mindepth 1 | LC_ALL=C sort | tr '\n' ' ')"
[[ "$held" == "./SHELLCUE_RELEASE_P12_BASE64.txt ./SHELLCUE_RELEASE_P12_PASSWORD.txt ./certificate.pem " ]] \
    || die "the key folder must hold exactly three files; it holds: $held"
for f in "$key"/*; do
    [[ "$(stat -f '%Lp' "$f")" == 600 ]] || die "$f is not mode 600"
done
for f in SHELLCUE_RELEASE_P12_PASSWORD.txt SHELLCUE_RELEASE_P12_BASE64.txt; do
    if grep -q -F -f "$key/$f" "$RUNNER_TEMP/make-signing-key.out"; then
        die "the key script printed the content of $f"
    fi
done
printf -- '--> the key folder holds three files of mode 600, and the output holds no secret\n'

# The guest script refuses modified tracked files, so the throwaway certificate is committed locally.
before="$(git -C "$src" rev-parse HEAD)"
trap 'git -C "$src" checkout --quiet --detach "$before" || true' EXIT
cp -- "$key/certificate.pem" "$src/scripts/release/certificate.pem"
git -C "$src" add -- scripts/release/certificate.pem
git -C "$src" -c user.name="release-path.sh" -c user.email="release-path@localhost" \
    commit --quiet -m "Throwaway release certificate for release-path.sh"

bash "$src/scripts/release/make-signing-key.sh" "$other_key" >/dev/null
SHELLCUE_RELEASE_P12_BASE64="$(< "$other_key/SHELLCUE_RELEASE_P12_BASE64.txt")"
SHELLCUE_RELEASE_P12_PASSWORD="$(< "$other_key/SHELLCUE_RELEASE_P12_PASSWORD.txt")"
export SHELLCUE_RELEASE_P12_BASE64 SHELLCUE_RELEASE_P12_PASSWORD
must_refuse "holds another certificate than" bash "$guest" sign-import
SHELLCUE_RELEASE_P12_BASE64="$(< "$key/SHELLCUE_RELEASE_P12_BASE64.txt")"
SHELLCUE_RELEASE_P12_PASSWORD="$(/usr/bin/openssl rand -hex 32)"
must_refuse "cannot open the release identity" bash "$guest" sign-import
unset SHELLCUE_RELEASE_P12_BASE64 SHELLCUE_RELEASE_P12_PASSWORD

SHELLCUE_RELEASE_P12_BASE64="$(< "$key/SHELLCUE_RELEASE_P12_BASE64.txt")" \
    SHELLCUE_RELEASE_P12_PASSWORD="$(< "$key/SHELLCUE_RELEASE_P12_PASSWORD.txt")" \
    bash "$src/scripts/ci/step.sh" macos sign-import

# Variants of the honest tar; sign-packed must refuse each and make no disk image.
mkdir -- "$hostile"
cp -- "$tar_path" "$hostile/honest.tar"
pack() {
    local name="$1"
    shift
    COPYFILE_DISABLE=1 tar --no-xattrs --no-acls --no-fflags --uid 0 --gid 0 "$@" -cf "$hostile/$name.tar" -C "$hostile/$name" ShellCue.app
    printf -- '--> variant %s:\n' "$name"
    LC_ALL=C tar -tvf "$hostile/$name.tar" | grep -E 'link|extra|\.\.|Info\.plist|MacOS/shellcue$' | sed 's/^/      /' || true
}
variant() {
    mkdir -- "$hostile/$1"
    tar -xf "$hostile/honest.tar" -C "$hostile/$1"
}
refuse_variant() {
    cp -- "$hostile/$1.tar" "$tar_path"
    must_refuse "$2" bash "$guest" sign-packed
    [[ ! -e "$dmg" ]] || die "sign-packed refused variant $1 but left $dmg"
}

variant symlink
ln -s /etc/hosts "$hostile/symlink/ShellCue.app/Contents/Resources/link"
pack symlink
refuse_variant symlink "neither a plain file nor a folder"

variant extra
printf 'extra\n' > "$hostile/extra/ShellCue.app/Contents/MacOS/extra"
pack extra
refuse_variant extra "must hold exactly"

variant dotdot
pack dotdot -s ',^ShellCue\.app/Contents/Info\.plist$,ShellCue.app/Contents/../Contents/Info.plist,'
refuse_variant dotdot "with '..' in it"

variant plist
printf '<!-- changed -->\n' >> "$hostile/plist/ShellCue.app/Contents/Info.plist"
pack plist
refuse_variant plist "is not the one this commit writes"

# sign-packed must never run what the tar holds: this program writes a marker when it runs.
marker="$RUNNER_TEMP/sign-packed-ran-the-app"
variant runs
printf '#include <stdio.h>\nint main(void) { FILE *f = fopen(MARKER, "w"); if (!f) return 1; fputs("ran\\n", f); return fclose(f) != 0; }\n' \
    > "$hostile/marker.c"
xcrun clang -arch arm64 -O2 -DMARKER="\"$marker\"" -o "$hostile/runs/ShellCue.app/Contents/MacOS/shellcue" "$hostile/marker.c"
rm -f -- "$marker"
"$hostile/runs/ShellCue.app/Contents/MacOS/shellcue"
[[ -f "$marker" ]] || die "the marker program did not write $marker when run directly, so the check below would prove nothing"
rm -f -- "$marker"
pack runs
cp -- "$hostile/runs.tar" "$tar_path"
bash "$guest" sign-packed
[[ ! -e "$marker" ]] || die "sign-packed ran a program from the tar: $marker exists"
printf -- '--> sign-packed signed the marker program without running it\n'

cp -- "$hostile/honest.tar" "$tar_path"
bash "$src/scripts/ci/step.sh" macos sign-packed
bash "$src/scripts/ci/try-install.sh" "$dmg"
