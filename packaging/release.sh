#!/usr/bin/env bash
# Generate release sources and the corresponding AUR recipe from the committed
# tree and exact pinned Reveal.js gitlink. No network access is needed.
set -euo pipefail
if [[ $# != 1 ]]; then
    echo "Usage: $0 OUTPUT_DIRECTORY" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
version=$(git show HEAD:Cargo.toml | sed -n 's/^version = "\([^"]*\)"$/\1/p' | head -n 1)
if [[ ! $version =~ ^2\.[0-9]+\.[0-9]+$ ]]; then
    echo "Expected a stable Slidown 2 version, got: $version" >&2
    exit 1
fi
pinned=$(git rev-parse HEAD:reveal.js)
actual=$(git -C reveal.js rev-parse HEAD)
if [[ $pinned != "$actual" ]]; then
    echo "Reveal.js submodule does not match the committed gitlink" >&2
    exit 1
fi
stem="slidown-$version"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git archive --format=tar --prefix="$stem/" HEAD | tar -xf - -C "$tmp"
mkdir -p "$tmp/$stem/reveal.js"
git -C reveal.js archive --format=tar HEAD dist LICENSE | tar -xf - -C "$tmp/$stem/reveal.js"
test -f "$tmp/$stem/Cargo.lock"
test -f "$tmp/$stem/reveal.js/dist/reveal.js"
test -f "$tmp/$stem/reveal.js/dist/plugin/notes.js"
test -f "$tmp/$stem/reveal.js/LICENSE"

# Stable ordering, timestamps and ownership for the same commit and toolchain.
timestamp=$(git show -s --format=%ct HEAD)
tar --sort=name --mtime="@$timestamp" --owner=0 --group=0 --numeric-owner \
    -C "$tmp" -cf - "$stem" | gzip -n > "$out/$stem.tar.gz"
checksum=$(sha256sum "$out/$stem.tar.gz" | cut -d ' ' -f 1)
printf '%s  %s.tar.gz\n' "$checksum" "$stem" > "$out/$stem.tar.gz.sha256"
mkdir -p "$out/aur"
sed -e "s/@VERSION@/$version/g" -e "s/@SHA256@/$checksum/g" \
    "$tmp/$stem/packaging/arch/stable/PKGBUILD.in" > "$out/aur/PKGBUILD"
cp "$tmp/$stem/license.txt" "$out/aur/LICENSE"
bash -n "$out/aur/PKGBUILD"
(cd "$out" && sha256sum -c "$stem.tar.gz.sha256")
bash "$tmp/$stem/packaging/prepare-reveal.sh" \
    "$tmp/$stem/reveal.js" "$tmp/reveal-runtime"
test -f "$tmp/reveal-runtime/plugin/notes/notes.js"
printf 'Generated %s and aur/PKGBUILD\n' "$stem.tar.gz"
