#!/bin/sh
# Signs files of a release, so the apps take them as updates (core/src/update.rs):
#
#   tools/sign-release.sh 0.2.49 Tether-0.2.49-setup.exe Tether-0.2.49-arm64-v8a.apk
#
# Makes FILE.sig next to each, to attach to the release under that name. The
# key (KEY) is only on the machine releases are made on: without it, the
# apps open the release's page instead of updating themselves.
set -eu
version=$1; shift
key=${KEY:-$HOME/.config/tether-release/update.key}
statement=$(mktemp)
trap 'rm -f "$statement" "$statement.sig"' EXIT
for file in "$@"; do
    printf 'tether release\n%s\n%s\n%s\n' "$version" "$(basename "$file")" "$(sha256sum < "$file" | cut -d' ' -f1)" > "$statement"
    openssl pkeyutl -sign -rawin -inkey "$key" -in "$statement" -out "$statement.sig"
    od -An -v -tx1 "$statement.sig" | tr -d ' \n' > "$file.sig"
    echo "$file.sig"
done
