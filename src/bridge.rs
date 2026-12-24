//! The line between Rust and Qt (cpp/shell.cpp). C++ owns the window and the event loop and
//! calls `App`; Rust never calls back into the interface. It queues events that C++ collects
//! after every call, so nothing is ever re-entered.

use crate::app::App;
use crate::icons;

// Tests never start Qt, so they call neither `run_shell` nor `wake`.
#[cfg_attr(test, allow(dead_code))]
#[cxx::bridge]
pub mod ffi {
    /// A filled rectangle in view coordinates, color 0xAARRGGBB (not premultiplied).
    #[derive(Clone, Copy, Debug, Default)]
    struct Fill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: u32,
    }

    /// A tile to draw: `linear` when it is stretched.
    #[derive(Clone, Copy, Debug, Default)]
    struct Quad {
        id: u64,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        linear: bool,
    }

    /// Opaque BGRA pixels to upload as texture `id`.
    #[derive(Debug, Default)]
    struct TileData {
        id: u64,
        w: i32,
        h: i32,
        data: Vec<u8>,
    }

    /// Everything the page view shows, back to front.
    #[derive(Debug, Default)]
    struct Frame {
        under: Vec<Fill>,
        quads: Vec<Quad>,
        over: Vec<Fill>,
        add: Vec<TileData>,
        drop: Vec<u64>,
    }

    /// Something for the interface: a name and JSON.
    #[derive(Debug, Default)]
    struct UiEvent {
        name: String,
        data: String,
    }

    #[derive(Clone, Copy, Debug, Default)]
    struct Scroll {
        x: f64,
        y: f64,
        max_x: f64,
        max_y: f64,
        view_w: f64,
        view_h: f64,
    }

    /// BGRA pixels, premultiplied. `id` is the request they answer.
    #[derive(Debug, Default)]
    struct Pixels {
        id: u64,
        w: i32,
        h: i32,
        data: Vec<u8>,
    }

    extern "Rust" {
        type App;

        // Commands and input
        fn run(self: &mut App, id: &str, arg: &str);
        fn key(self: &mut App, key: i32, mods: u32, focus: u8) -> bool;
        fn press(self: &mut App, clicks: i32, x: f64, y: f64, shift: bool);
        fn drag_to(self: &mut App, x: f64, y: f64, x0: f64, y0: f64);
        fn pan_start(self: &mut App);
        fn release(self: &mut App);
        fn hover(self: &mut App, x: f64, y: f64) -> i32;
        fn leave(self: &mut App);
        fn scroll_by(self: &mut App, dx: f64, dy: f64) -> bool;
        fn scroll_to(self: &mut App, x: f64, y: f64);
        fn scroll_info(self: &App) -> Scroll;
        fn autoscroll(self: &mut App, dt: f64) -> bool;
        fn zoom_live(self: &mut App, factor: f64, x: f64, y: f64);
        fn zoom_settle(self: &mut App);
        fn resize(self: &mut App, w: f64, h: f64, scale: f64);

        // Output
        fn frame(self: &mut App) -> Frame;
        fn take_dirty(self: &mut App) -> bool;
        fn frame_wanted(self: &App) -> bool;
        fn take_events(self: &mut App) -> Vec<UiEvent>;
        fn take_thumbs(self: &mut App) -> Vec<Pixels>;

        // What Qt noticed
        fn pump(self: &mut App);
        fn textures_lost(self: &mut App);
        fn desktop_theme(self: &mut App, dark: bool);
        fn theme_file_changed(self: &mut App);
        fn doc_file_changed(self: &mut App);
        fn thumb(self: &mut App, id: u64, what: &str, width: i32);
        fn cancel_thumb(self: &mut App, id: u64);
        fn web_allow(self: &mut App, url: &str, main_frame: bool) -> bool;
        fn closing(self: &mut App);

        fn icon_pixels(name: &str, size: i32, argb: u32) -> Pixels;
        fn trim_heap();
        fn debug_on() -> bool;
    }

    unsafe extern "C++" {
        include!("shell.h");
        /// Open the window and run until it closes.
        fn run_shell(app: Box<App>) -> i32;
        /// Have the main thread call `App::pump` soon. Callable from any thread.
        fn wake();
    }
}

fn icon_pixels(name: &str, size: i32, argb: u32) -> ffi::Pixels {
    let size = size.clamp(8, 512);
    match icons::render(name, size, argb) {
        Some(data) => ffi::Pixels { id: 0, w: size, h: size, data },
        None => ffi::Pixels::default(),
    }
}

fn trim_heap() {
    crate::trim_heap()
}

fn debug_on() -> bool {
    crate::debug()
}
