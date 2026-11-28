# Slidown 2

**Live Markdown presentations for Linux.** Write slides in your favorite editor,
save, and Slidown automatically follows the slide you changed.

Slidown combines [Pandoc](https://pandoc.org/) and [Reveal.js](https://revealjs.com/)
with a native Rust, GTK4 and WebKitGTK desktop application. It is inspired by
[Deckset](https://www.decksetapp.com/) and supports native Wayland without forcing
X11.

## Features

- Live preview with automatic navigation to the edited slide.
- Horizontal and vertical slides, themes and speaker notes.
- Translucent editing mode and distraction-free fullscreen.
- Recent presentations, per-document themes and restored window state.
- Open in the browser, standalone HTML export and PDF export using Reveal.js.
- Native desktop launcher and Markdown file association.

## Install on Arch Linux / CachyOS

The development PKGBUILD is available in this repository (not yet on the AUR):

```sh
git clone https://github.com/riccardomarotti/slidown.git
cd slidown/packaging/arch
makepkg -si
```

Launch Slidown from your application menu or run:

```sh
slidown presentation.md
```

Install Chromium for optional PDF export.

## Build from source

```sh
sudo pacman -S --needed rust gtk4 webkitgtk-6.0 pandoc-cli pkgconf
git clone --recurse-submodules https://github.com/riccardomarotti/slidown.git
cd slidown
cargo run -- example.md
```

For Ubuntu dependencies, detailed usage and tests, see [the developer guide](README-v2.md).

## Markdown

```markdown
# First slide

Write your content in Markdown.

# Next horizontal slide

## Vertical slide

### Subheading within this slide

More content.
```

Press F2 to toggle translucent editing mode and F11 for fullscreen. Escape exits
either mode. On Wayland, keeping a window above an external editor is controlled
by your compositor.

## Project status

Slidown 2 is the Rust implementation, maintained on the main development branch
`master`. The original Python/PyQt implementation is preserved on
[legacy](https://github.com/riccardomarotti/slidown/tree/legacy); its older
AppImage releases remain available on [GitHub Releases](https://github.com/riccardomarotti/slidown/releases).

See [CHANGELOG.md](CHANGELOG.md) for changes.

Licensed under [GPL-3.0](license.txt). Reveal.js is MIT-licensed.
