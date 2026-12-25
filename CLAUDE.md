# docview

Fast PDF and HTML viewer for Linux (Hyprland + pywal), sibling of `../allwrite` (same command
registry, palette, theme code); the interface is modelled on `../filefinder`. Rust logic +
a thin Qt 6 / QML shell + poppler-glib. Web pages use Qt WebEngine (Chromium).
Replaces GNOME Papers on this machine. (Until v0.1.4 it was GTK 4 + WebKitGTK.)

## Priorities

1. **Low RAM and CPU**: for PDFs under 100-150 MB PSS while in use, lower is better; 0% idle CPU.
   No polling or idle timers: everything is event driven (inotify, D-Bus signals, Qt events).
   One-shot debounce timers after activity are fine. HTML costs more (Chromium), keep it minimal.
2. A nice GUI that stays out of the way: works at once, nothing extra on screen.
3. Every action is a command in `src/commands.rs`, dispatched in `App::run` (`src/app.rs`).
   Buttons, keys, menu and palette all run commands; do not wire behavior anywhere else.

## Commands

```
cargo build --release                       # target/release/docview
cargo test --release
cargo run --release --example make_sample -- tests/fixtures/sample.pdf 12
scripts/shot.sh out.png [file] ['cmd;cmd'] [WxH] [seconds]   # screenshot on hidden workspace 9
scripts/measure.sh [pid]                    # PSS / RSS / GPU memory / CPU of the whole process tree
scripts/smoke.sh file...                    # off-screen run through the interface, fails on QML errors (CI)
scripts/install.sh [--default]              # per-user install into ~/.local
```

## Do not disturb the desktop

The user works on this machine while sessions run. Never open the app on their workspace, and
do not create outputs, nested compositors or extra X servers (it disrupts their session).
- `scripts/shot.sh` launches the app natively on workspace 9 with `hl.exec_cmd(cmd, { workspace =
  "9 silent", render_unfocused = true })` and captures the window with `grim -T <stableId>`.
  Without `render_unfocused` a hidden window gets no frame callbacks. With it, it is drawn at
  15 fps: smoothness at 120 Hz cannot be judged there, only CPU cost.
- `DOCVIEW_RUN="cmd;sleep:300;type:text;key:Ctrl+F;click:x,y;dclick:x,y;drag:x0,y0,x1,y1;move:x,y;wheel:x,y,dy;flick:x,y,dy;bench:N;resize:W,H;expose:0;expose:1;grab:out.png"`
  runs command ids (with arguments) and fake input, delivered as Qt events (`script` in
  cpp/shell.cpp). The window is **not focused** then: real keys go through
  `hyprctl dispatch 'hl.dsp.send_shortcut({ mods = "", key = "Next", window = "address:0x..." })'`.
  Measure memory that way too: focus makes Qt read the clipboard, which loads more code.
  Now and then those keys do not arrive; check that the page moved.
- `expose:0` / `expose:1` hide and show the window as a workspace change does. `grab:` saves what
  docview draws: use it when `grim` shows a stale picture (Hyprland can stop taking frames from a
  hidden window while docview goes on drawing).
- `DOCVIEW_DEBUG=1` logs commands, keys and timing. `DOCVIEW_SIZE=WxH` sets the window size.
  `KEEP=1`, `DOCVIEW_ENV="A=1"` and `DOCVIEW_TEST_HOME=dir` are for shot.sh.
- shot.sh points the XDG directories at a temp dir; never let tests write the user's real
  `~/.config/docview`, `~/.local/state/docview` or `~/.local/share/docview`.
- `pkill -f <pattern>` can match the shell running it and kill the tool call. Use anchored
  patterns; `pkill -x docview` also kills a docview the user has open.
- Use only `tests/fixtures/sample.pdf` (generated) for committed screenshots, never the user's PDFs.
- Kill leftovers when done and check `hyprctl activeworkspace`.

## Layout

```
src/                 all logic; no Qt here
  main.rs      entry, lean env (Vulkan on the iGPU, no NVIDIA / lavapipe; malloc settings)
  bridge.rs    the cxx bridge: what C++ may call on App, plus frame / event types
  app.rs       App: state for the interface, App::run, pickers, sidebar, settings, web reports
  view.rs      page view: layout, scrolling, tiles, selection, links, search, highlights, history
  render.rs    worker thread with its own poppler::Document; 512px tiles and page thumbnails
  covers.rs    covers for the start screen (cached in ~/.cache/docview/covers)
  layout.rs    pure page placement, fit zoom, rotation math
  web.rs       HTML: what may load, Chromium flags, import of old WebKit localStorage
  pdf.rs       poppler wrapper + FFI (links, outline, highlight annots, selection, atomic save)
  commands.rs  registry (+ MENU)   keymap.rs  combos, overrides   picker.rs  fuzzy lists
  style.rs     palette -> derived colors, marker colors    theme.rs  pywal -> desktop -> built-in
  icons.rs     Lucide SVGs (data/icons) drawn with cairo
  config.rs    ~/.config/docview/config.toml    state.rs  recent files + positions
cpp/shell.cpp        window, input, PageView (scene graph item that draws tiles), portals, D-Bus,
                     file watching, WebEngine loading, DOCVIEW_RUN
qml/                 interface, only `import QtQuick` (no Controls / Dialogs / svg: they cost RAM)
build.rs             rcc + moc + cxx-build through pkg-config
examples/make_sample.rs   generates the test / screenshot PDF
```

How the sides talk: C++ calls methods on `App`; Rust never calls Qt (except `wake`), it queues
`UiEvent { name, json }`, which `Shell::drain` hands out after every call. `state` carries only
changed keys into the QML map `ui`, `theme` into `pal`, `tips` into `tips`; other events reach
`onSent` in Main.qml. QML calls `app.run("command-id", arg)`.

## Things that are easy to get wrong

- **RAM is lost to things Qt loads by itself.** `setLibraryPaths({})` after the window is shown
  keeps image-format plugins (HEIF, AVIF, x265...: 20 MB) out: Qt loads them all when it looks
  at the clipboard. `QSG_ATLAS_*` keeps the icon atlas at 1024 px (else 32 MB, and ~130 MB of
  graphics memory with allocator rounding). `QSG_NO_DEPTH_BUFFER=1`. No platform theme plugin.
- **The render worker closes its document after 0.8 s of rest** (poppler caches grow with every
  page) and reuses one pixel buffer. `M_MMAP_THRESHOLD` gives tiles their own mappings.
- **Draw-ahead must fit in the cache** (`view.rs`, 0.7 x `cache_limit`), and wanted tiles count as
  used; else tiles are evicted and requested forever at 100% CPU (a test covers this).
- **Web pages are local-only and offline** (`FLAGS` in web.rs: refusing proxy, no DNS, no WebRTC
  UDP; Web.qml refuses non-local navigation, permissions, pop-ups). Links go to the browser. Do
  not loosen this without the user asking. `--enable-low-end-device-mode` saves memory but paints
  in 16-bit color unless `--disable-rgba-4444-textures` is there too.
- WebEngine is loaded with QLibrary on the first HTML open; Web.qml is in a Loader and is destroyed
  when a PDF opens. `WebEngineProfilePrototype` needs Qt 6.9 and its `instance()` is null until
  the component completes.
- **Qt fires `sceneGraphAboutToStop` on every workspace change**, and the web view then frees the
  page's image while the scene still draws it (garbled page). `keepPage` in shell.cpp disconnects
  it. To check: open a page, `expose:0;expose:1` under `VK_LAYER_KHRONOS_validation`; there must
  be no `VUID-vkCmdDraw*` error.
- When the mouse goes from one row to the next, the new row is entered before the old one is left:
  a shared "hovered row" may only be cleared by the row that still owns it.
- Programs docview starts must go through `launch` / `launch_uri` / `spawn_self` in main.rs, which
  remove docview's env overrides.
- **Highlights are drawn by the render worker**, not poppler (its appearance has rounded ends):
  `pdf::render_without_highlights` looks `poppler_page_render_full` up with dlsym (poppler
  >= 25.02; older: plain render), `render::draw` fills the quads with a multiply operator.
  Theme colors go through `Palette::marker`, which keeps them light enough to read through.
- Coordinates: `pdf::Rect` and `DocPoint` are **unrotated page points, top-left origin**. poppler's
  link / annot / find rects are bottom-left (flipped in pdf.rs); selection APIs are top-left.
  Only layout and drawing see rotated coordinates.
- poppler objects are not thread safe: the main thread, the render worker and each search thread
  open their own `poppler::Document`. After a highlight edit the file is saved atomically (temp +
  rename) and the worker is re-pointed via `set_doc`. The file watcher ignores our own save by
  comparing (mtime, len) with `own_save`.
- Render results carry a generation; older ones are dropped. Pages touched by an annotation edit
  keep their old tiles on screen until fresh ones arrive.
- Going fullscreen from workspace 9 moves the window to the active workspace: do not test it there.
- In QML an `id` hides a property of the same name (`text` in a Prompt was the label).
- The software renderer (`gpu = false`) draws only ready-made nodes under transform nodes; see PageNode.
- The window must work at any size: Hyprland tiles windows.
- `MALLOC_ARENA_MAX` in the env is read before `main`; use `mallopt` (done in `lean_env`).
- Edition 2024: `gen` is a reserved keyword. cxx does not accept `cfg_attr` inside the bridge.
- Unit tests must not touch Qt symbols (`cfg(test)` stubs in main.rs).

## Measured (2026-12-25, 1440x810 window at scale 2, 116-page PDF / large HTML notes, medians of 3)

| | docview 0.2 | 0.1.4 (GTK) | Chromium |
|---|---|---|---|
| PDF: window / PSS open / after 60 PgDn | 230 ms / 75 / 99 MB | 889 ms / 94 / 137 MB | 2.8 s / 482 / 540 MB |
| PDF: graphics memory | 214 MB | 170 MB | 257 MB |
| HTML: window / PSS open / after 60 PgDn | 468 ms / 336 / 354 MB | 3.2 s / 315 / 352 MB | 2.7 s / 465 / 487 MB |
| Idle CPU over 10 s (PDF / HTML) | 0 / 0 s | 0 / 0.14 s | 0.12 / 0.27 s |

After a web page, a PDF in the same window keeps ~245 MB: Chromium cannot be unloaded.

## Git and releases

Public repository `ahaan-shah/docview`, branch `main`. Commit after each working change.
Releasing (same flow as ../spotsie, Linux only):
1. Write `packaging/release-notes/vX.Y.Z.md` (summary, then New / Changed / Fixed / Removed,
   each item leading with a bold user-facing result).
2. With everything else committed, `scripts/release.sh X.Y.Z` sets the version in Cargo.toml,
   Cargo.lock and the PKGBUILD, commits and makes the annotated tag. It does not push.
3. Push only when the user asks: `git push && git push origin vX.Y.Z`, then
   `gh workflow run release.yml --ref vX.Y.Z`.
`.github/workflows/release.yml` builds in a Debian 13 container (x86-64 + ARM64; Qt 6.8 is
the floor: a Qt binary needs at least the Qt it was built with, so never build releases on Arch) and publishes tarballs, `.deb`, `.rpm`, the source archive
and `checksums.txt`, with the notes file as the release body. The root `install.sh` downloads that tarball.
