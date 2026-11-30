# Publishing slidown-git to the AUR

This is a VCS development package. Before submitting, verify that no conflicting
package is already in the official Arch repositories or the AUR. Follow the
[ArchWiki AUR submission guidelines](https://wiki.archlinux.org/title/AUR_submission_guidelines).

Build and test the current recipe with `makepkg -si`. Then regenerate the
metadata with `makepkg --printsrcinfo > .SRCINFO`.

An AUR account with an authorized SSH key is required. For a new package, clone
its AUR repository into a separate directory:

```sh
git clone ssh://aur@aur.archlinux.org/slidown-git.git
```

Copy the PKGBUILD from this directory into that checkout. Include a copy of
the project's `license.txt` as `LICENSE` for the packaging recipe, which is
distributed under the same GPL-3.0-only license as Slidown. From the AUR checkout:

```sh
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD .SRCINFO LICENSE
git commit -m "Add slidown-git package"
git push
```

Do not overwrite an existing package owned by another maintainer. Keep the VCS
source pointed at a maintained branch. AUR submission is separate from tagging
a stable application release.

# Publishing the stable slidown package

The stable package builds a fixed version from source, not the development
branch. It conflicts with slidown-git; either variant retains the same
user configuration.

The source archive includes the exact committed Reveal.js dist and license.
The stable PKGBUILD template is in stable/PKGBUILD.in; never submit it with
placeholders. A stable Git tag (e.g. v2.1.0, matching Cargo.toml and Cargo.lock)
triggers the test workflow and, only after tests pass, publishes:

- slidown-<version>.tar.gz: complete buildable source archive.
- slidown-<version>.tar.gz.sha256: source archive checksum.
- slidown-aur-<version>.tar.gz: generated PKGBUILD, .SRCINFO and LICENSE.

## Automatic AUR publication

Create a dedicated SSH key, register its public key with your AUR account
and store the private key as the GitHub repository secret
`AUR_SSH_PRIVATE_KEY`. The separate `aur` job runs only after the stable
release succeeds, downloads the actual published source and recipe, verifies
the SHA-256 and .SRCINFO, and commits only PKGBUILD, .SRCINFO and LICENSE to
the stable AUR repository. It uses the official pinned Arch Linux SSH host
key, never force-pushes, refuses downgrades or unrelated existing packages,
and treats an identical already-published recipe as success. The SSH key
is available only in the push step and removed afterwards. If publication
fails due to a transient error, rerun the failed job. If the publisher needs
a fix, push the fix to master and run the **Publish stable package to AUR**
workflow for the existing release tag. The workflow verifies the original
published assets without recreating or moving the tag.

```sh
gh workflow run aur.yml --ref master -f tag=v2.1.0
```

The metadata generator uses a writable temporary copy of the PKGBUILD in
a pinned Arch Linux container. CI exercises generation and verification
before any release is published.

Check that the package name is available before the first publication.
For manual publication or local verification, in a separate directory:

```sh
git clone ssh://aur@aur.archlinux.org/slidown.git
cd slidown
curl -fL https://github.com/riccardomarotti/slidown/releases/download/v2.1.0/slidown-aur-2.1.0.tar.gz | tar -xz
makepkg --verifysource
makepkg -si
makepkg --printsrcinfo > .SRCINFO
git add PKGBUILD .SRCINFO LICENSE
git commit -m "Package Slidown 2.1.0"
git push origin HEAD:master
```

The stable recipe requires a Pandoc CLI provider at version 3.12.1 or newer.
If the official Arch package is older, install a current compatible provider
(such as pandoc-bin if its package metadata satisfies the dependency) before
building. Check with pacman -T 'pandoc-cli>=3.12.1'. Do not bypass dependency
or checksum checks. The automated workflow does not bypass these dependency requirements.
The release tests run on Ubuntu; a full native Arch package build should
also be verified locally.
