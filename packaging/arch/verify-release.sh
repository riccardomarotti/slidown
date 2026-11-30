#!/usr/bin/env bash
# Verify existing release assets without modifying the published source.
# No credentials are needed to check local assets.
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 RELEASE_ASSETS_DIRECTORY VERSION" >&2
    exit 2
fi
out=$(cd "$1" && pwd)
version=$2
[[ $version =~ ^2\.[0-9]+\.[0-9]+$ ]] || { echo "Not a stable Slidown version" >&2; exit 1; }
scripts=$(cd "$(dirname "$0")" && pwd)
archive="slidown-$version.tar.gz"
test -s "$out/$archive"
expected=$(sha256sum "$out/$archive" | cut -d ' ' -f 1)
# Match the exact expected archive name and digest, rather than accepting
# arbitrary paths from a checksum file.
test "$(cat "$out/$archive.sha256")" = "$expected  $archive"
echo "$archive: checksum OK"
mkdir -p "$out/aur"
tar -xzf "$out/slidown-aur-$version.tar.gz" -C "$out/aur" PKGBUILD .SRCINFO LICENSE
grep -Fxq "sha256sums=('$expected')" "$out/aur/PKGBUILD"
bash -n "$out/aur/PKGBUILD"
bash "$scripts/print-srcinfo.sh" "$out/aur" > "$out/generated.SRCINFO"
diff -u "$out/aur/.SRCINFO" "$out/generated.SRCINFO"
grep -Fxq 'pkgbase = slidown' "$out/aur/.SRCINFO"
grep -Fxq 'pkgname = slidown' "$out/aur/.SRCINFO"
test "$(awk '$1 == "pkgver" && $2 == "=" { print $3; exit }' "$out/aur/.SRCINFO")" = "$version"
echo "Published AUR recipe matches generated metadata"
