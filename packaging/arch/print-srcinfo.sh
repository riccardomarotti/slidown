#!/usr/bin/env bash
# makepkg --printsrcinfo still requires a writable BUILDDIR.
# Use a disposable, writable copy of the recipe and the same UID as the runner.
set -euo pipefail
if [[ $# != 1 ]]; then
    echo "Usage: $0 RECIPE_DIRECTORY" >&2
    exit 2
fi
recipe=$(cd "$1" && pwd)
test -s "$recipe/PKGBUILD"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$recipe/PKGBUILD" "$tmp/PKGBUILD"
# This exact Arch image was used in the successful v2.1.0 release job.
docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp \
    -v "$tmp:/pkg" -w /pkg \
    archlinux:base-devel@sha256:949ecb1661609ab7e8f6854ba03efd62792e7a796313738e94b040c095c20d91 \
    makepkg --printsrcinfo
