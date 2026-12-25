<div align="center">

<img src="logos/pdf-viewer-blue.svg" width="128" alt="docview icon">

# docview

**A small, fast PDF and web page viewer for Linux that stays out of your way.**

Pages in the middle, one bar, a sidebar when you want it, and every action one key away. It renders
in the background, keeps a small, capped cache, and uses no CPU while you read.

[Install](#install) · [Features](#features) · [Keyboard](#keyboard) · [Settings](#settings) · [Your data](#your-data) · [Building](#building-from-source)

<img src="docs/screenshots/viewer.png" alt="A PDF open in docview, with the sidebar, a highlight and selected text" width="900">

</div>

docview is built with Rust, [Qt 6](https://www.qt.io) and
[poppler](https://poppler.freedesktop.org), the same PDF engine GNOME's
Papers uses. Web pages are shown with
[Qt WebEngine](https://doc.qt.io/qt-6/qtwebengine-overview.html), Chromium's engine. It is part of the same family as
[allwrite](https://github.com/ahaan-shah/allwrite): the same look, the same
command palette and shortcut sheet, and it follows your
[pywal](https://github.com/dylanaraps/pywal) colours live. It was made for
Hyprland, and runs on any Linux desktop.

## Features

**Reading.**
- Continuous scrolling or one page at a time, single pages or two-page spreads (with the cover on its own, like a book).
- Fit width, fit page, or any zoom from 10% to 800%: `Ctrl` + wheel and pinch zoom around the pointer.
- Night mode recolours pages with your theme's background and text colours, and keeps figures recognisable.
- Focus mode (`Ctrl Shift F`) hides everything but the document, for PDFs and web pages. `Esc` brings the rest back.
- Rotate pages, presentation mode (`F5`) and fullscreen (`F11`).
- docview remembers where you were in every document, and its zoom, layout and rotation.

<img src="docs/screenshots/dual-night.png" alt="Two pages side by side in night mode" width="900">

**Text.**
- Select by dragging, double-click a word, triple-click a line, `Shift`-click to extend. Selections can span pages, and are also put on the primary selection for middle-click paste.
- Find (`Ctrl F`) searches the whole document on a background thread, shows every match, and counts them as it goes.
- Highlights (`Ctrl H`) are saved into the PDF itself, so every other viewer sees them. With nothing selected, `Ctrl H` highlights the current search match, so you can highlight without touching the mouse. Select text and a small bar offers the marker colors and copy. Remove with `Delete`, undo and redo with `Ctrl Z` / `Ctrl Shift Z`, and jump between them with `Ctrl Shift H`.

**Getting around.**
- The sidebar (`F9` or `S`) has the contents, page thumbnails and your highlights.
- The start screen shows your recent documents with their covers.
- Type a page number or label (`iv`, `12`) in the top bar, or press `Ctrl G`.
- Go to any section of the outline (`Ctrl Shift O`) or any link on the page (`Ctrl Shift L`) from a searchable list.
- Links work, with back and forward (`Alt ←` / `Alt →`) like a browser.

**Web pages too.** Open an `.html` file and docview shows it with Chromium's
engine (Qt WebEngine), scrolled on the GPU. It has the same bar, sidebar and shortcuts as a PDF:

- The sidebar lists the page's headings and follows where you are.
- Find (`Ctrl F`), zoom, night mode (`Ctrl Shift N`), back and forward.
- Reload (`Ctrl R`), and open in your browser (`Ctrl Shift B`).
- docview remembers your place in every page, and what the page itself saved (quiz progress, a theme choice).

<img src="docs/screenshots/web.png" alt="A web page in docview with its headings in the sidebar" width="900">

The page gets plain keys, so scrolling and typing into forms work as in a
browser. Edit the file and the page reloads.

docview only opens web pages saved on your computer, and keeps them offline:
- Pages can't use the network. Remote images, scripts, fonts and requests are blocked, so a page can't download anything or send anything out.
- Links to websites, and `docview https://…`, open in your normal browser.
- Requests for your location, camera, microphone or notifications are always refused.
- WebGL and pop-ups are off.

Chromium's engine is loaded only when you open a page. Reading PDFs never pays for it.
This needs Qt WebEngine 6.9 or newer; without it, PDFs work as before.

**Every action in one place.** All actions live in a single command
registry, so the top bar buttons, keyboard shortcuts and the command palette
(`Ctrl P`) can never drift apart. The palette also opens recent files, and a
short menu (`F10`) has the things you rarely need.

<table>
<tr>
<td><img src="docs/screenshots/palette.png" alt="The command palette, filtered to fit commands"></td>
<td><img src="docs/screenshots/home.png" alt="The start screen with recent documents and their covers"></td>
</tr>
<tr>
<td><img src="docs/screenshots/menu.png" alt="The menu, with focus mode selected"></td>
<td><img src="docs/screenshots/focus.png" alt="Focus mode: only the page"></td>
</tr>
</table>

**Your colours, live.** Three colour modes: system, light and dark
(`Ctrl Shift T` or settings). In system mode docview reads pywal's `colors.json`
and recolours the moment your wallpaper changes, with no restart; without pywal
it follows your desktop's light or dark preference and accent colour through
the XDG portal.

**Light on your computer.**
- About **75 MB** of memory with a 116-page book open, and about 100 MB after scrolling through it. Rendered pages live in a cache capped at 48 MB (`cache_mb`).
- The window is up in about a quarter of a second.
- No CPU while idle: there are no timers or polling. The file and your palette are watched with inotify.
- Smooth scrolling on HiDPI and high-refresh screens: pages are composited on the integrated GPU with Vulkan, never the NVIDIA GPU, so a sleeping discrete GPU on a hybrid laptop stays asleep. `gpu = false` switches to software rendering. Without a Vulkan driver docview falls back to software by itself.
- A web page takes about 340 MB, all of Chromium's processes counted.

Measured on one laptop (Iris Xe, 2880×1620 window), against Chromium with an empty profile:

| | docview, PDF | Chromium, PDF | docview, web page | Chromium, web page |
|---|---|---|---|---|
| Window on screen | 0.23 s | 2.8 s | 0.47 s | 2.7 s |
| Memory, just opened | 75 MB | 482 MB | 336 MB | 465 MB |
| Memory, after 60 × `PgDn` | 99 MB | 540 MB | 354 MB | 487 MB |

**Live reload.** When the PDF changes on disk (say, LaTeX rebuilt it),
docview reloads it and keeps your place.

**Safe with your files.** Saving highlights writes a temporary file and
renames it over the original, so a crash never leaves a half-written PDF.
docview never changes a document unless you add or remove a highlight.

## Install

### One line (any Linux distribution)

```bash
curl -fsSL https://raw.githubusercontent.com/ahaan-shah/docview/main/install.sh | sh
```

The script installs `docview` into `~/.local/bin` and adds a menu entry and
icon, just for you (no root). It works on x86-64 and ARM64 and checks the
download against the release's `checksums.txt`.
- To also make docview your default app for PDF files, use `sh -s -- --default` in place of `sh`.
- To install a specific version, set `DOCVIEW_VERSION=0.1.0` first.
- To uninstall, use `sh -s -- --uninstall` in place of `sh`. Your settings are kept.

docview needs **Qt 6.8 or newer** and **poppler-glib**: current Arch, Fedora 42+, Debian 13+ or Ubuntu 25.04+.

| Distribution | Packages |
|---|---|
| Arch | `qt6-declarative poppler-glib` |
| Debian / Ubuntu | `qml6-module-qtquick qt6-wayland libpoppler-glib8` |
| Fedora | `qt6-qtdeclarative qt6-qtwayland poppler-glib` |

Optional:
- Qt WebEngine 6.9 or newer to open HTML files: `qt6-webengine` on Arch, `qml6-module-qtwebengine` on Debian and Ubuntu, `qt6-qtwebengine` on Fedora. (Debian 13 has 6.8: PDFs only there.) The `.deb` and `.rpm` packages recommend it.
- `python-pywal` (or `pywal16`) for live colours.

### Debian, Ubuntu and Fedora packages

The [latest release](https://github.com/ahaan-shah/docview/releases/latest)
has `.deb` and `.rpm` packages for x86-64 and ARM64, and portable `.tar.gz`
archives with the binary, icon and `.desktop` file.

```bash
sudo apt install ./docview_*_amd64.deb        # Debian / Ubuntu
sudo dnf install ./docview-*.x86_64.rpm       # Fedora
```

### Arch Linux

```bash
git clone https://github.com/ahaan-shah/docview.git
cd docview/packaging && makepkg -si
```

## Keyboard

| Keys | Does |
|---|---|
| `Ctrl O` · `Ctrl Shift R` · `Ctrl R` | Open · open recent · reload |
| `Ctrl P` | Command palette |
| `Ctrl ,` | Settings |
| `Ctrl K` or `Ctrl /` | All shortcuts |
| `↑` `↓` `←` `→` or `J` `K` `H` `L` | Scroll |
| `Space` · `Shift Space` · `PgDn` · `PgUp` | Scroll a screen |
| `N` · `P` | Next · previous page |
| `Home` / `G` · `End` / `Shift G` | First · last page |
| `Ctrl G` | Go to page |
| `Ctrl Shift O` · `Ctrl Shift L` | Go to section · follow a link |
| `Alt ←` · `Alt →` | Back · forward |
| `Ctrl =` / `=` · `Ctrl -` / `-` · `Ctrl 0` · `Z` | Zoom in · out · 100% · zoom to… |
| `W` · `F` | Fit width · fit page |
| `C` · `D` · `Shift D` | Continuous · dual pages · cover page |
| `I` / `Ctrl Shift N` | Night mode |
| `Ctrl Shift T` | Color mode: system (pywal), light, dark |
| `F9` or `S` · `Ctrl B` | Sidebar · top bar |
| `F10` | Menu |
| `R` · `Shift R` | Rotate clockwise · counterclockwise |
| `F5` · `F11` · `Ctrl Shift F` | Presentation · fullscreen · focus mode |
| `Ctrl F` or `/` · `F3` / `Shift F3` | Find · next / previous match |
| `Ctrl C` · `Ctrl A` | Copy · select the page's text |
| `Ctrl H` · `Delete` · `Ctrl Shift H` | Highlight · remove highlight · go to highlight |
| `Ctrl Z` · `Ctrl Shift Z` | Undo · redo highlight changes |
| `Ctrl I` · `Ctrl Shift P` | Document properties · print |
| `Esc` | Clear the selection, close find, leave presentation or focus mode |
| `Ctrl W` / `Ctrl Q` | Close |

On a web page, keys without `Ctrl` or `Alt` go to the page, as in a browser:
arrows, `Space` and `PgDn` scroll, and you can type into forms. Shortcuts with
`Ctrl`, `Alt` or an F-key work as above, plus:

| Keys | Does |
|---|---|
| `Ctrl Shift B` | Open the page in your web browser |
| `Ctrl` + wheel | Zoom |

Any shortcut can be changed in the config file (see below).

### From the command line

```bash
docview                  # recent documents
docview paper.pdf        # open a document
docview notes.html       # open a web page
```

To make docview the default for web pages too (it does not become the
default for anything on its own):

```bash
xdg-mime default docview.desktop text/html
```

## Settings

Most settings are in the settings panel (`Ctrl ,`) and apply immediately.
They're saved to `~/.config/docview/config.toml`, which you can also edit by
hand:

```toml
[view]
fit = "width"            # "width", "page" or "none" (then `zoom` is used)
zoom = 1.0
continuous = true
dual = false
cover = true             # in dual mode, the first page sits on its own
night = false

[app]
restore_position = true
highlight = "color3"     # pywal slot (color1..color15, accent) or "#rrggbb"
font = "Inter"           # UI font
cache_mb = 48            # memory for rendered pages
mode = "system"          # "system" (pywal, else desktop light/dark), "light" or "dark"
topbar = true
gpu = true               # Vulkan; false = software rendering (choppier)

[keys]                   # command id = key combo; several: "H, Ctrl+H"
highlight = "Ctrl+H"
night = "Ctrl+Shift+I"

[theme]                  # palette slot = pywal key or hex colour
accent = "color4"
```

Command ids are listed in [`src/commands.rs`](src/commands.rs).

## Your data

There's no account, no telemetry and no update check, and docview never
touches the network: web pages are cut off from it too (links open in your
browser). docview keeps a list of recent files and your place in each
document in `~/.local/state/docview/state.json`.

## Building from source

You need Rust (stable) and the Qt 6 and poppler-glib development files
(Arch: `qt6-declarative poppler-glib`; Debian / Ubuntu: `g++ qt6-base-dev qt6-declarative-dev libpoppler-glib-dev`;
Fedora: `gcc-c++ qt6-qtdeclarative-devel poppler-glib-devel`). Qt WebEngine isn't needed to build:
docview loads it at run time, the first time a web page is opened.

```bash
cargo build --release          # target/release/docview
cargo test --release
scripts/install.sh             # install the build into ~/.local (--default: default PDF app)
```

`cargo run --example make_sample -- sample.pdf` writes the sample document
used for the tests and the screenshots above.

## License

MIT
