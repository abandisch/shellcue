#!/bin/bash
# Makes the release signing identity for the macOS app: the files the GitHub environment "release" needs, and the
# public certificate for the repository. Run once by the owner; CI runs it for a throwaway identity.
# Must stay compatible with macOS /bin/bash 3.2.

set -euo pipefail

# Files in the home folder must not be able to shadow the system tools.
export PATH="/usr/bin:/bin:/usr/sbin:/sbin"
umask 077

SIGN_NAME="ShellCue Release Signing"
SIGN_DAYS=3650
B64_FILE="SHELLCUE_RELEASE_P12_BASE64.txt"
PW_FILE="SHELLCUE_RELEASE_P12_PASSWORD.txt"
CERT_FILE="certificate.pem"

die() {
    printf 'make-signing-key.sh: %s\n' "$*" >&2
    exit 1
}

[[ $# -le 1 ]] || { printf 'usage: make-signing-key.sh [output-folder]\n' >&2; exit 2; }
case "${1:-}" in
    -h|--help) printf 'usage: make-signing-key.sh [output-folder]   (default: %s)\n' "$HOME/shellcue-release-key"; exit 0 ;;
esac
dir="${1:-$HOME/shellcue-release-key}"
case "$dir" in
    /*) ;;
    *) die "the output folder must be an absolute path: $dir" ;;
esac
# The printed commands quote the path in single quotes.
case "$dir" in
    *"'"*|*$'\n'*) die "the output folder must not contain a single quote or a line break: $dir" ;;
esac
[[ ! -e "$dir" && ! -L "$dir" ]] || die "$dir already exists; this script never replaces it"

made=0
finish() {
    local rc=$?
    if [[ $made -eq 1 ]]; then
        if [[ $rc -ne 0 ]]; then
            rm -rf -- "$dir" || true
            printf 'make-signing-key.sh: failed; %s and everything in it are deleted\n' "$dir" >&2
        else
            rm -rf -- "$dir/work" || true
        fi
    fi
}
trap finish EXIT
trap 'exit 130' INT
trap 'exit 129' HUP
trap 'exit 143' TERM

mkdir -- "$dir" || die "cannot make $dir"
made=1
work="$dir/work"
mkdir -- "$work"

cat > "$work/req.cnf" <<EOF
[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = $SIGN_NAME
[ext]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
EOF

printf -- '--> making the key and the self-signed certificate "%s" (RSA 2048, %s days) with %s\n' \
    "$SIGN_NAME" "$SIGN_DAYS" "$(/usr/bin/openssl version)"
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -sha256 -days "$SIGN_DAYS" -config "$work/req.cnf" \
    -keyout "$work/key.pem" -out "$dir/$CERT_FILE" 2>/dev/null || die "openssl could not make the key and certificate"
/usr/bin/openssl rand -hex 32 | tr -d '\n' > "$dir/$PW_FILE"
grep -Eq '^[0-9a-f]{64}$' "$dir/$PW_FILE" || die "the password file does not hold 64 hex characters"
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$dir/$CERT_FILE" -name "$SIGN_NAME" \
    -out "$work/identity.p12" -passout "file:$dir/$PW_FILE" || die "openssl could not make the p12"
rm -f -- "$work/key.pem"

/usr/bin/openssl pkcs12 -in "$work/identity.p12" -passin "file:$dir/$PW_FILE" -nokeys -clcerts -out "$work/check.pem" 2>/dev/null \
    || die "the p12 does not open with its password"
/usr/bin/openssl x509 -in "$work/check.pem" -outform DER -out "$work/check.der"
/usr/bin/openssl x509 -in "$dir/$CERT_FILE" -outform DER -out "$work/cert.der"
cmp -s -- "$work/check.der" "$work/cert.der" || die "the p12 holds another certificate than $CERT_FILE"

/usr/bin/openssl base64 -A -in "$work/identity.p12" -out "$dir/$B64_FILE"
[[ "$(wc -l < "$dir/$B64_FILE" | tr -d ' ')" -le 1 ]] || die "$B64_FILE is not a single line"
/usr/bin/openssl base64 -d -A -in "$dir/$B64_FILE" -out "$work/decoded.p12"
cmp -s -- "$work/decoded.p12" "$work/identity.p12" || die "$B64_FILE does not decode to the p12"

rm -rf -- "$work"
chmod 600 "$dir/$B64_FILE" "$dir/$PW_FILE" "$dir/$CERT_FILE"
held="$(cd "$dir" && find . -mindepth 1 | LC_ALL=C sort | tr '\n' ' ')"
[[ "$held" == "./$B64_FILE ./$PW_FILE ./$CERT_FILE " ]] || die "$dir must hold exactly the three files; it holds: $held"
# The files are complete and verified: from here on, nothing may delete them.
made=0

printf -- '--> certificate:\n'
/usr/bin/openssl x509 -in "$dir/$CERT_FILE" -noout -subject -dates | sed 's/^/      /'
/usr/bin/openssl x509 -in "$dir/$CERT_FILE" -noout -fingerprint -sha1 | sed 's/^/      /'
/usr/bin/openssl x509 -in "$dir/$CERT_FILE" -noout -fingerprint -sha256 | sed 's/^/      /'
printf -- '--> files in %s (mode 600):\n' "$dir"
printf '      %-34s %s\n' "$B64_FILE" "secret: the key and the certificate" "$PW_FILE" "secret: the password of the key" \
    "$CERT_FILE" "public: the certificate"
cat <<EOF
--> The key exists only in this folder: it has no other copy. If it is lost or replaced, macOS asks every user to
    grant ShellCue its permissions again.
--> Next steps:
    1. Store the content of $B64_FILE and $PW_FILE in 1Password.
    2. On GitHub, open Settings > Environments > release, and paste each into the environment secret of the same name.
       To put a file's content on the clipboard:
         pbcopy < '$dir/$B64_FILE'
         pbcopy < '$dir/$PW_FILE'
    3. Copy $CERT_FILE to scripts/release/certificate.pem in the repository. It is public and is to be committed.
    4. Delete the folder:
         rm -rf '$dir'
    5. Clear the clipboard:
         pbcopy < /dev/null
EOF
