# Slidown 2 — developer guide

Slidown is a native Linux desktop application for live Markdown presentations.
The original Python/PyQt implementation is preserved on the `legacy` branch.

## Quick start

Arch Linux / CachyOS:

```sh
sudo pacman -S --needed rust gtk4 webkitgtk-6.0 pandoc-cli pkgconf
git clone --recurse-submodules https://github.com/riccardomarotti/slidown.git
cd slidown
cargo run -- example.md
```

Ubuntu 24.04:

```sh
sudo apt install libgtk-4-dev libwebkitgtk-6.0-dev pkg-config build-essential
```

Install a recent stable Rust toolchain separately on Ubuntu. GTK 4.10+ and
WebKitGTK 6.0 are required. Install [Pandoc 3.12.1 or newer](https://pandoc.org/installing.html)
(the CI uses Pandoc 3.14); older distribution packages use incompatible Reveal.js
plugin paths. Reveal.js 6.0.2 is pinned to the official upstream repository.
If you already have a checkout, synchronize its submodule URL and commit:

```sh
git submodule sync --recursive
git submodule update --init --recursive
```

Run without an argument to reopen the last presentation, if it still exists.
Otherwise, use **Open** to choose a local Markdown file. An explicit Markdown
argument always takes precedence. Slidown also restores the last normal window
size and maximized state, but never starts in fullscreen. Window position and
tiling remain under the compositor's control. Open the file in your preferred
editor and save changes; the preview follows the first modified slide.
Use `#` for horizontal slides, `##` for vertical slides within the current
horizontal group, and `###` for subheadings inside a slide. Slidown explicitly
sets Pandoc's slide level to 2 so the layout is not inferred from the document.
The toolbar uses symbolic GTK icons, with tooltips for each action.
**Recent presentations** lists the last ten existing documents, newest first.
F11 toggles distraction-free fullscreen (GTK header and status bar are hidden;
Reveal.js slide controls remain available). Escape exits fullscreen or edit mode.
Use **Edit mode** (F2) for a translucent preview with an adjustable opacity
slider (80% by default). Entering fullscreen disables translucency. Keep the
window floating/above the editor using your compositor's own window rules:
GTK4 does not provide a portable always-on-top request on Wayland.
Themes are saved per document in the existing Slidown JSON config under
`$XDG_CONFIG_HOME/slidown/config.json` (normally `~/.config/slidown/config.json`).
Preferences from Slidown 1 are preserved, including its last opened document.

## Arch Linux package (development)

The [`slidown-git` package](https://aur.archlinux.org/packages/slidown-git) is
available on the AUR and tracks `master`:

```sh
yay -S slidown-git
```

For local development or packaging changes, the PKGBUILD is also included in
this repository:

```sh
cd packaging/arch
makepkg -si
```

The `slidown-git` package installs the release binary, the original icon,
Reveal.js assets and the desktop launcher with the same application ID used
by GTK. It appears in application launchers and in the Markdown **Open With**
menu; it does not change the default editor. Chromium remains optional.

The packaged Reveal.js runtime includes compatibility paths for older Pandoc
templates. The pinned Reveal.js submodule is fetched separately by makepkg,
and Cargo dependencies are fetched during `prepare()` before the offline build.
The AUR metadata is included alongside the PKGBUILD. The package has been
installed successfully on CachyOS and is published on the AUR.
See [AUR packaging instructions](packaging/arch/README.md).
The committed Cargo lockfile pins Rust dependencies. Stable packages will use a release tag.

## Custom themes

Select **Document (YAML)** in the toolbar to follow the Markdown's metadata.
This is the default for new presentations; if no theme is specified, white is
used. An explicit toolbar selection (preset or custom theme) overrides the
document's visual theme, including YAML `theme`, `css`, and Slidown
header/footer configuration. Choose Document (YAML) to restore the document's
own settings. The Markdown file is never changed.

```yaml
---
theme: white
css: company.css
---
```

The CSS file is relative to the Markdown document, so this setup is portable.
For example, open [examples/custom-theme.md](examples/custom-theme.md) with
**Document (YAML)** selected. The renderer embeds CSS and supported resources
through Pandoc; browser and PDF export use the same rendering path.

For reusable personal themes, use the **Manage custom CSS themes** toolbar
menu to import a CSS file, export the selected custom theme, or open the
themes directory (`$XDG_CONFIG_HOME/slidown/themes/`, normally
`~/.config/slidown/themes/`). Imported files appear as **Custom: name** in the
theme selector and overlay the white Reveal.js base. All 14 bundled Reveal.js
6 themes are also available. Imported names must contain only letters,
numbers, underscores or hyphens; existing themes are never silently overwritten.

To refer to an installed custom theme from YAML, use:

```yaml
---
theme: "custom:company"
---
```

### Portable templates

Use **Export portable template** in the theme menu to produce a single CSS
file containing the selected custom theme, header/footer logos, local CSS
image references, and font files referenced by `@font-face`. On another
computer, choose **Import portable template** and select that file. The
original installed theme is unchanged. Portable import can also embed local
assets from a CSS file before copying it into the theme library.

The normal CSS import/export actions remain available for external references.
Portable operations support common image formats and WOFF/WOFF2/TTF/OTF
font files through CSS `url()` and `image-set()`. Missing files, remote URLs,
unsupported file types and `@import` produce an error; inline imported
stylesheet rules first. Assets are limited to 16 MiB each, 32 MiB total
newly embedded, and 64 MiB for the resulting CSS. Embedded SVGs should be
self-contained. Only embed files you have permission to redistribute.
System font names alone do not include font files. Use the editor's
**Embed text font** or **Embed heading font** buttons to include a font face
(normal weight); additional weights/styles can be defined in Advanced CSS.
The template requires Slidown for its base theme and recurring bands, but
not the source assets. It does not contain slide content.

Edit CSS in your preferred editor and press Reload to refresh both the theme
list and preview. External CSS files are not yet monitored automatically.

### Visual Theme Editor

Open **Manage custom CSS themes → Theme Editor**. Start with a bundled base
or the selected custom theme. Choose colors with GTK color pickers, adjust
font families, text and H1 sizes, heading case and weight, and block spacing.
Blank fields inherit their values. Advanced CSS remains editable and is
preserved; visual controls append overrides after it. A separate sample
presentation updates through the same Pandoc/Reveal.js renderer. When the
toolbar follows Document (YAML), the editor starts from the resolved theme.
Nonempty visual overrides and advanced CSS still take precedence over the
bundled base.

Use **Save & Apply** to save the theme and select it for the current document.
New themes receive an unused suggested name. Change the name to save a copy;
replacing another existing theme requires explicit confirmation.
Cancel discards unsaved changes. Themes remain ordinary CSS with Slidown
metadata comments. When using such a CSS file directly in another Markdown
document, specify its corresponding bundled base in YAML as well.

### Recurring headers and footers

In the Theme Editor, expand **Header** or **Footer**. Each band has left,
center and right text, an optional logo with configurable alignment, text
color and size, horizontal inset, separator and first-slide visibility.
Empty bands are disabled. Use `{title}`, `{author}`, `{date}`,
`{slide}` and `{total}` for dynamic document metadata and sequential slide
numbers (including vertical slides).

The settings are stored in the theme's CSS metadata and are reusable across
presentations. A logo selected in the GUI remains a reference to its original
file until you export a portable template, which embeds it. Relative logo
paths in installed themes resolve alongside the CSS. Embedded logos can be
replaced or cleared in the editor.

In **Document (YAML)** mode, a presentation can define or replace either
band in its own YAML. Explicit preset/custom selections use their own bands
instead:

```yaml
---
title: Project overview
author: Product team
date: November 2026
slidown:
  header:
    left: "{title}"
    right: Internal
    logo: logo.svg
    logo_position: left
    hide_first: true
  footer:
    left: Confidential
    center: "{date}"
    right: "{slide} / {total}"
    color: "#365070"
    font_size: 18
    inset: 24
    separator: true
---
```

In Document mode, YAML logos are relative to the Markdown document. Setting `header: false`
or `footer: false` disables the corresponding saved band; `slidown: false`
disables both. Use `# Heading {.no-header}`, `{.no-footer}` or
`{.no-chrome}` to omit bands from individual slides (or a vertical stack).
Bands appear on every normal slide and on Reveal.js PDF pages, including
vertical slides. They are hidden in overview and explicit scroll view;
automatic narrow-window scroll activation is disabled for decks with bands
and for theme previews. Slidown
reserves an outer margin of at least 22% when bands are configured; very
dense or overflowing slides may still need manual layout adjustments.
Logos and other supported resources are embedded by Pandoc during HTML/PDF
rendering. Open [examples/company-presentation.md](examples/company-presentation.md)
for a complete example.

## Browser and export

**Open in web browser** renders the current saved source and theme and opens
an independent HTML snapshot in the default browser. It remains available
after Slidown closes, but does not follow edits live. Snapshots are stored in
the user cache (normally `~/.cache/slidown/browser`) and files older than seven
days are pruned on subsequent browser launches.

Use **Export → HTML** to save a standalone Reveal.js presentation with its
current theme and embedded resources. The exported HTML can be opened in a
browser without Slidown; externally hosted scripts or media may still need a
network connection. Speaker notes remain available in the HTML.

**Export → PDF** uses Reveal.js's own print view, waits for its layout to
finish, and asks a temporary headless Chromium instance to print with CSS page
sizes and backgrounds. Vertical slides are included in reading order, speaker
notes are omitted, and fragments are consolidated by default. Overlong slides
can span multiple pages. Videos and interactive content are static in a PDF.
The output uses the same theme/layout rules but browser/font differences can
still affect the exact appearance.

Chromium or Google Chrome is needed only for PDF export. On Arch/CachyOS:

```sh
sudo pacman -S --needed chromium
```

If the browser is installed under another name, set `SLIDOWN_CHROMIUM` to its
executable path. Exports use the latest saved Markdown, run in a background
thread, and do not replace an existing destination until generation succeeds.

## Architecture

- GTK4 + WebKitGTK 6.0: native GUI and Reveal.js rendering, no forced X11 mode.
- Pandoc converts Markdown from the source directory with embedded resources.
- Reveal.js is reused from the pinned upstream git submodule. For installed
  builds it can also be supplied in the data directory or via
  `SLIDOWN_REVEAL_DIR`.
- GIO monitors the containing directory, including atomic editor saves.
  A 180 ms debounce and a single background renderer coalesce updates;
  results superseded by newer changes are discarded.
- The slide diff compares complete HTML, including images, markup and nested
  vertical slide positions; an unchanged deck keeps the current slide.
- Temporary generated HTML is separate from the Markdown and is cleaned up
  when its window is closed. Markdown and neighboring HTML are never overwritten.

## Tests

```sh
cargo test --no-default-features  # rendering and slide diff without a GUI
cargo test --all-targets          # also compile the GTK/WebKit application
```

The rendering integration test requires Pandoc and the initialized Reveal.js
submodule. To additionally exercise PDF rendering, install Chromium/Chrome and
Poppler utilities (`pdfinfo`, `pdftotext`) and run:

```sh
SLIDOWN_TEST_PDF=1 cargo test --no-default-features
```

## Migration checklist

- [x] Native GTK4 application and file chooser
- [x] Markdown conversion, themes, external editor and fullscreen
- [x] Debounced live preview and slide change detection
- [x] Core tests and Linux CI workflow
- [x] Initial preview, theme switching, fullscreen and live updates tested on Wayland (CachyOS/Umbriel)
- [ ] Validate new edit mode visually on Wayland
- [x] Persist per-document themes (compatible with Slidown 1)
- [x] Custom CSS theme library, import/export and YAML theme selection
- [x] Visual theme editor
- [x] Recurring headers and footers
- [x] Portable presentation templates with bundled assets
- [x] Restore last opened presentation and normal/maximized window state
- [x] Recent presentations menu
- [x] Standalone HTML export and Reveal.js print-view PDF export
- [x] HTML and PDF export verified by the user and Linux CI
- [x] Open presentation in default browser
- [x] Translucent edit mode with adjustable opacity
- [ ] Optional compositor-specific floating/always-on-top integration
- [x] Desktop entry, original icon, Markdown association and local Arch PKGBUILD
- [x] Validate initial Arch package installation on CachyOS
- [x] Prepare AUR metadata and submission instructions
- [x] Publish `slidown-git` to AUR
- [x] Prepare stable `slidown` release archive and checksummed PKGBUILD generation
- [ ] Publish a stable `slidown` package
- [ ] Flatpak / AppImage packages
- [ ] Capture a current desktop screenshot

The Rust implementation is now the main version of Slidown. Preview currently reloads the
generated HTML after a real change, rather than patching the Reveal.js DOM.
External asset changes may require pressing Reload; only the Markdown file is
watched. The preview executes local presentation HTML/JavaScript, so open
trusted presentations only.
