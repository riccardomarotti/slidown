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
