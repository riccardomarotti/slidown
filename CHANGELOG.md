# Changelog

## [2.1.0]

### Fixed
- Inject recurring-band CSS through Pandoc header-includes instead of matching a closing head tag inside the embedded Reveal Notes plugin.
- Constrain oversized logos and verify horizontal alignment and top/bottom placement in real WebKit, Chromium and PDF rendering tests.
- Explicit theme selections override document-level CSS and recurring bands; Document (YAML) restores authored settings.
- Reload the live WebView after Save & Apply, even for the already-selected theme.
- Suggest unused names for new custom themes and ask for confirmation before replacing another existing theme.
- Share Reveal's scaled canvas for screen header/footer positioning instead of calculating a separate transform.
- Load Theme Editor previews via unique local HTML files, matching the main WebKit window and export path.
- Keep slide mode in narrow theme previews and decks with recurring bands.
- Start the Theme Editor from the resolved YAML theme; preserve literal angle-bracket text in bands.

### Added
- Automatic stable AUR publication after successful release tests, with pinned SSH host verification and downgrade protection.
- Stable source archives including the pinned Reveal.js runtime and a checksummed Arch/AUR package recipe.
- Portable single-file CSS templates with embedded local logos, images and fonts, plus font-file pickers in the Theme Editor.
- Configurable headers and footers in themes and document YAML, including logos, dynamic metadata, slide numbering and PDF rendering.
- Native visual Theme Editor with live sample preview, advanced CSS and reusable base themes.
- User CSS theme library with import/export and per-document theme selection.
- Document (YAML) mode, including native Pandoc CSS metadata and named installed custom themes.
- All 14 bundled Reveal.js 6 themes, with custom styles shared by preview, HTML, browser and PDF.

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/)

## [2.0.0] - Unreleased

### Added
- Recent presentations menu (ten documents) and automatic restoration of the last presentation.
- Default-browser opening with independent standalone HTML snapshots.
- Persistent per-document themes and window state.
- Native GTK desktop launcher, icon, Markdown association and Arch PKGBUILD.
- Standalone HTML export and Chromium-based Reveal.js PDF export, including vertical slides.
- Adjustable translucent editing mode and symbolic GTK toolbar.

### Changed
- Complete rewrite in Rust with GTK4 and WebKitGTK, using native Wayland rather than forced X11.
- Reveal.js upgraded to the pinned upstream 6.0.2 release.
- Explicit Pandoc slide level: horizontal `#`, vertical `##`.
- Debounced file monitoring and asynchronous rendering/export.
- Fullscreen hides the application toolbar and status bar.
- PDF export no longer needs wkhtmltopdf.

### Validation
- Initial live preview, vertical slides, HTML/PDF export and Arch package installation verified on CachyOS.
- Linux CI covers rendering, preferences, desktop metadata and PDF output.
- Release candidate and revised edit-mode icon accepted on CachyOS.
- Python implementation preserved on the legacy branch.

## [1] - 2025-06-28

### Changed
- **Migration from PyInstaller to AppImage**: Switched packaging from PyInstaller binaries to AppImage format for better Linux compatibility
- Build environment upgraded to Ubuntu 24.04 for better compatibility
- Improved error handling for WebView deletion during file changes
- Enhanced application metadata for better Linux desktop integration

### Fixed
- Application icon now displays correctly on all desktop environments (X11/Wayland)
- Browser opening functionality now works reliably in packaged builds
- Fixed race conditions in file monitoring that caused crashes during file editing
- Resolved compatibility issues between X11 and Wayland environments

### Technical
- Force X11 mode (`QT_QPA_PLATFORM=xcb`) for consistent icon display across desktop environments
- Added protection against RuntimeError when WebView is deleted during file changes
- AppImage packaging provides better desktop integration and dependency isolation
- Manual AppDir creation with appimagetool ensures proper Python environment setup

## [0] - 2025-06-19

### Added
- Live markdown presentation preview with reveal.js
- PDF export functionality using pandoc and wkhtmltopdf
- Multiple presentation themes
- Speaker notes support (excluded from PDF export)
- Event-driven file monitoring 
- CLI command: `slidown presentation.md`
- Improved library compatibility by removing problematic system libraries
