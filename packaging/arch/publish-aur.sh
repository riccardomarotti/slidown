#!/usr/bin/env bash
# Publish only the stable Slidown recipe, never binaries or source archives.
# Invoked after successful tests and release creation.
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: $0 RECIPE_DIRECTORY VERSION" >&2
    exit 2
fi
recipe=$(cd "$1" && pwd)
version=$2
[[ $version =~ ^2\.[0-9]+\.[0-9]+$ ]] || { echo "Not a stable Slidown version" >&2; exit 1; }
hosts="$(cd "$(dirname "$0")" && pwd)/aur-known_hosts"
test -s "$hosts"
test -s "$recipe/PKGBUILD"
test -s "$recipe/.SRCINFO"
test -s "$recipe/LICENSE"
bash -n "$recipe/PKGBUILD"
grep -Fxq 'pkgbase = slidown' "$recipe/.SRCINFO"
grep -Fxq 'pkgname = slidown' "$recipe/.SRCINFO"
test "$(awk '$1 == "pkgver" && $2 == "=" { print $3; exit }' "$recipe/.SRCINFO")" = "$version""
grep -Eq '^[[:space:]]+url = https://github\.com/riccardomarotti/slidown$' "$recipe/.SRCINFO"

# Ensure the name has not been added to the official repositories.
curl --fail --silent --show-error --retry 3 \
    'https://archlinux.org/packages/search/json/?name=slidown' |
    jq -e '.results | all(.pkgname != "slidown")' >/dev/null ||
    { echo "Could not confirm that slidown is absent from official repositories" >&2; exit 1; }

umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [[ -z "${AUR_SSH_PRIVATE_KEY:-}" ]]; then
    echo "Configure the AUR_SSH_PRIVATE_KEY repository secret" >&2
    exit 1
fi
printf '%s\n' "$AUR_SSH_PRIVATE_KEY" > "$tmp/key"
unset AUR_SSH_PRIVATE_KEY
chmod 600 "$tmp/key"
# Fail immediately on an invalid key or a key that needs a passphrase.
ssh-keygen -y -P '' -f "$tmp/key" >/dev/null
cp "$hosts" "$tmp/known_hosts"
export GIT_SSH_COMMAND="ssh -i '$tmp/key' -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile='$tmp/known_hosts' -o GlobalKnownHostsFile=/dev/null -o HostKeyAlgorithms=ssh-ed25519 -o BatchMode=yes -o ConnectTimeout=30"

git -c init.defaultBranch=master clone ssh://aur@aur.archlinux.org/slidown.git "$tmp/aur"
cd "$tmp/aur"
old_version=""
if git rev-parse --verify HEAD >/dev/null 2>&1; then
    # Refuse to overwrite an unrelated package, including an old repository
    # left behind after a deleted AUR submission. Do not source its PKGBUILD.
    if [[ ! -f .SRCINFO ]] ||
       ! grep -Fxq 'pkgbase = slidown' .SRCINFO ||
       ! grep -Eq '^[[:space:]]+url = https://github\.com/riccardomarotti/slidown/?$' .SRCINFO; then
        echo "Existing AUR repository is not a recognized Slidown package" >&2
        exit 1
    fi
    old_version=$(awk '$1 == "pkgver" && $2 == "=" { print $3; exit }' .SRCINFO)
    if [[ ! $old_version =~ ^2\.[0-9]+\.[0-9]+$ ]]; then
        echo "Unexpected installed AUR pkgver: $old_version" >&2
        exit 1
    fi
    if [[ $(printf '%s\n%s\n' "$old_version" "$version" | sort -V | tail -n 1) != "$version" ]]; then
        echo "Refusing to downgrade AUR from $old_version to $version" >&2
        exit 1
    fi
fi

cp "$recipe/PKGBUILD" "$recipe/.SRCINFO" "$recipe/LICENSE" .
git add -- PKGBUILD .SRCINFO LICENSE
if git diff --cached --quiet; then
    echo "AUR already has the exact Slidown $version recipe"
    exit 0
fi
if [[ $old_version == "$version" ]]; then
    echo "AUR already has this version with different files; use a new release or update pkgrel manually" >&2
    exit 1
fi
git -c user.name='github-actions[bot]' \
    -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
    commit -m "Update slidown to $version"
# Never force-push. A concurrent/manual change must be reviewed, not erased.
git push origin HEAD:refs/heads/master
echo "Published slidown $version to AUR"
