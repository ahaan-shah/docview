//! docview: a light PDF and HTML viewer. The logic is Rust; Qt Quick draws the interface.

mod app;
mod bridge;
mod commands;
mod config;
mod covers;
mod icons;
mod keymap;
mod layout;
mod pdf;
mod picker;
mod render;
mod state;
mod style;
mod theme;
mod view;
mod web;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::OnceLock;

/// Variables docview set for itself: removed again for programs it launches.
static OWN_VARS: OnceLock<Vec<&'static str>> = OnceLock::new();

/// The user's Qt platform theme, which docview runs without but passes on.
static QT_THEME: OnceLock<std::ffi::OsString> = OnceLock::new();

/// Mesa's EGL vendor file (glvnd), in the places distributions put it.
const MESA_EGL: &[&str] = &["/usr/share/glvnd/egl_vendor.d/50_mesa.json", "/etc/glvnd/egl_vendor.d/50_mesa.json"];

/// Environment for a small footprint, set before Qt starts. Variables the user set win.
fn lean_env(gpu: bool) {
    let mut set = vec!["QTWEBENGINE_CHROMIUM_FLAGS"];
    let mut def = |k: &'static str, v: &str| {
        if std::env::var_os(k).is_none() {
            // SAFETY: called first thing in main, before any thread exists.
            unsafe { std::env::set_var(k, v) };
            set.push(k);
        }
    };
    if gpu {
        // Vulkan: Intel's and AMD's drivers are small, while OpenGL would load LLVM (+15 MB).
        def("QSG_RHI_BACKEND", "vulkan");
        // Keep out NVIDIA's driver (huge, and it wakes a sleeping discrete GPU), lavapipe
        // (software, LLVM) and implicit layers (NVIDIA's Optimus layer loads its GL library).
        def("VK_LOADER_DRIVERS_DISABLE", "*nvidia*,*lvp*");
        def("VK_LOADER_LAYERS_DISABLE", "~implicit~");
        if let Some(p) = MESA_EGL.iter().find(|p| Path::new(p).exists()) {
            def("__EGL_VENDOR_LIBRARY_FILENAMES", p);
        }
    } else {
        def("QT_QUICK_BACKEND", "software");
    }
    // Flat 2D pages need no depth buffer: a full-window surface less in graphics memory.
    def("QSG_NO_DEPTH_BUFFER", "1");
    // Qt sizes its icon atlas after the window: 32 MB of graphics memory at 2880 px, times the
    // allocator's rounding. Our icons fit in far less.
    def("QSG_ATLAS_WIDTH", "1024");
    def("QSG_ATLAS_HEIGHT", "1024");
    // A platform theme plugin (qt6ct, KDE) would only load widget styling docview never shows.
    if let Some(t) = std::env::var_os("QT_QPA_PLATFORMTHEME") {
        let _ = QT_THEME.set(t);
        unsafe { std::env::remove_var("QT_QPA_PLATFORMTHEME") };
    }
    let _ = OWN_VARS.set(set);
    // glibc gives every thread that allocates its own arena and keeps freed tile memory in
    // them. Two arenas are plenty (the env var would be read too late, so set it directly).
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // Tile buffers get their own mappings, so they leave no holes in the heap.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 << 10);
    }
}

/// Start another program without docview's environment, and forget about it.
fn launch(mut cmd: Command) {
    for v in OWN_VARS.get().into_iter().flatten() {
        cmd.env_remove(v);
    }
    if let Some(t) = QT_THEME.get() {
        cmd.env("QT_QPA_PLATFORMTHEME", t);
    }
    let name = cmd.get_program().to_string_lossy().into_owned();
    match cmd.stdin(Stdio::null()).stdout(Stdio::null()).spawn() {
        // Wait for it on the side, so it does not stay behind as a zombie.
        Ok(mut child) => drop(std::thread::Builder::new().stack_size(64 << 10).spawn(move || child.wait())),
        Err(e) => eprintln!("docview: could not start {name}: {e}"),
    }
}

/// A new docview window for `path`.
pub fn spawn_self(path: &Path) {
    let mut cmd = Command::new(std::env::current_exe().unwrap_or_else(|_| "docview".into()));
    cmd.arg(path);
    launch(cmd);
}

/// Open a link in the user's default app (browser, mail, ...).
pub fn launch_uri(uri: &str) {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(uri);
    launch(cmd);
}

/// Hand freed heap memory back to the system (after a burst of tile rendering or a search).
pub fn trim_heap() {
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Tell the main thread that a worker sent it something.
#[cfg(not(test))]
pub fn wake() {
    bridge::ffi::wake();
}
#[cfg(test)]
pub fn wake() {}

/// DOCVIEW_DEBUG=1: log commands, keys and timing to stderr.
pub fn debug() -> bool {
    static D: OnceLock<bool> = OnceLock::new();
    *D.get_or_init(|| std::env::var_os("DOCVIEW_DEBUG").is_some())
}

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    match arg.as_ref().and_then(|a| a.to_str()) {
        Some("--version" | "-V") => {
            println!("docview {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!("Usage: docview [FILE]\n\nOpens a PDF or HTML file. Without one, shows recent files.");
            return ExitCode::SUCCESS;
        }
        // Web addresses belong in the browser; docview only shows local files.
        Some(a) if a.contains("://") && !a.starts_with("file:") => {
            launch_uri(a);
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let file = arg.map(|a| a.to_str().and_then(web::path_of).unwrap_or_else(|| PathBuf::from(a)));
    let cfg = config::load();
    lean_env(cfg.app.gpu);
    let app = app::App::new(cfg, file);
    ExitCode::from(bridge::ffi::run_shell(Box::new(app)) as u8)
}
