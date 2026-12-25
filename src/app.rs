//! What docview does, without any toolkit. Every user action goes through `App::run(id)`;
//! the Qt side (cpp/shell.cpp, qml/) sends input here and shows the state and events it gets.

use crate::bridge::ffi::{Frame, Pixels, Scroll, UiEvent};
use crate::commands::{self, COMMANDS};
use crate::config::{self, Config};
use crate::covers::Covers;
use crate::keymap::{self, Keymap};
use crate::layout::{Fit, Opts};
use crate::pdf::{Doc, OpenError, Rect, Target};
use crate::picker::{Act, Item, Picker};
use crate::render::{self, Msg, Recolor, Thumb};
use crate::state::{self, Position, WebPlace};
use crate::style::{self, Palette, Rgb};
use crate::theme;
use crate::view::{Change, Colors, Place, View};
use crate::web;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::SystemTime;

/// What the window shows. The top bar, palette and commands adapt to it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Empty,
    Pdf,
    Html,
}

/// Commands that only make sense for a PDF (hidden from the top bar and palette for web pages).
const PDF_ONLY: &[&str] = &[
    "goto-page", "next-page", "prev-page", "first-page", "last-page", "links", "scroll-down", "scroll-up", "scroll-left",
    "scroll-right", "screen-down", "screen-up", "fit-width", "fit-page", "continuous", "dual", "cover", "rotate-right",
    "rotate-left", "presentation", "highlight", "unhighlight", "undo", "redo", "highlights", "highlight-color",
];
/// Commands that only make sense for a web page.
const HTML_ONLY: &[&str] = &["open-external"];
/// Commands that work without a document.
const ALWAYS: &[&str] = &["open", "open-recent", "close", "theme-mode", "fullscreen", "menu", "palette", "settings", "shortcuts", "escape"];

fn applies(id: &str, kind: Kind) -> bool {
    match kind {
        Kind::Html => !PDF_ONLY.contains(&id),
        Kind::Pdf => !HTML_ONLY.contains(&id),
        Kind::Empty => ALWAYS.contains(&id),
    }
}

const WEB_ZOOMS: &[f64] = &[0.3, 0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

/// Colors most people could not tell apart.
fn near(a: Rgb, b: Rgb) -> bool {
    (0..3).map(|i| a[i].abs_diff(b[i]) as u32).sum::<u32>() <= 36
}

/// Highlight colors on offer: the theme's own (pywal slots follow the wallpaper), then what
/// highlighter pens come in.
const HL_COLORS: &[&str] = &["color3", "accent", "#ffe45c", "#a8e88a", "#8fd0ff", "#ffb0d0", "#ffbe7d"];

/// Where the keyboard focus is, as the Qt side reports it.
mod focus {
    pub const TEXT: u8 = 1;
    pub const FIND: u8 = 2;
    pub const WEB: u8 = 3;
}

/// One entry of the sidebar's contents.
struct Node {
    title: String,
    depth: usize,
    /// Page label, for PDFs.
    page: String,
    /// Position in the document, to tell which section is being read.
    at: Option<(usize, f64)>,
    act: Act,
}

/// The open web page, as Web.qml reports it.
#[derive(Default)]
struct Page {
    path: PathBuf,
    url: String,
    title: String,
    loading: bool,
    back: bool,
    forward: bool,
    zoom: f64,
    /// Scroll offset and how far down that is (0..1).
    y: f64,
    progress: f64,
    /// Matches found (None while searching) and the current one.
    matches: Option<u64>,
    active: u64,
}

/// What a typed answer is for.
enum Ask {
    Password(PathBuf),
    Page,
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(p: &Path) -> Stamp {
    std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}

pub struct App {
    cfg: Config,
    state: state::State,
    keymap: Keymap,
    pal: Palette,
    desktop: theme::PortalState,
    view: View,
    kind: Kind,
    page: Page,
    engine: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// Events that must reach the interface before the state they come with.
    first: Vec<UiEvent>,
    events: Vec<UiEvent>,
    /// The state the interface has; only differences are sent.
    shown: Map<String, Value>,
    stale: bool,
    thumbs: Vec<Pixels>,
    thumb_gen: u64,
    covers: Covers,
    /// File from the command line, opened by "start".
    file: Option<PathBuf>,
    /// The document's file as it was read, to ignore unrelated directory changes.
    seen: Stamp,
    find_open: bool,
    find_text: String,
    find_case: bool,
    outline: Option<Vec<Node>>,
    closed: HashSet<usize>,
    /// Outline entries shown (indexes), top to bottom.
    rows: Vec<usize>,
    section: Option<usize>,
    tab: &'static str,
    marks: Vec<(usize, Rect, String, (u8, u8, u8))>,
    marks_gen: Arc<AtomicU64>,
    marks_known: bool,
    modal: Option<&'static str>,
    picker: Option<Picker>,
    ask: Option<Ask>,
    focus_mode: bool,
    fullscreen: bool,
    /// View settings to restore when presentation mode ends.
    presenting: Option<(Opts, Fit, f64)>,
}

fn home_short(p: &Path) -> String {
    let s = p.to_string_lossy();
    if let Some(home) = dirs::home_dir()
        && let Some(rest) = s.strip_prefix(home.to_string_lossy().as_ref()) {
            return format!("~{rest}");
        }
    s.into_owned()
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn percent(z: f64) -> String {
    format!("{}%", (z * 100.0).round())
}

impl App {
    pub fn new(cfg: Config, file: Option<PathBuf>) -> App {
        let (tx, rx) = channel();
        let desktop = theme::PortalState::default();
        let pal = Palette::from_theme(&theme::current(&cfg.app.mode, desktop, &cfg.theme));
        let mut app = App {
            keymap: Keymap::new(&cfg.keys),
            state: state::load(),
            view: View::new(tx.clone()),
            cfg,
            pal,
            desktop,
            kind: Kind::Empty,
            page: Page::default(),
            engine: false,
            tx,
            rx,
            first: Vec::new(),
            events: Vec::new(),
            shown: Map::new(),
            stale: true,
            thumbs: Vec::new(),
            thumb_gen: 0,
            covers: Covers::default(),
            file,
            seen: None,
            find_open: false,
            find_text: String::new(),
            find_case: false,
            outline: None,
            closed: HashSet::new(),
            rows: Vec::new(),
            section: None,
            tab: "contents",
            marks: Vec::new(),
            marks_gen: Arc::new(AtomicU64::new(0)),
            marks_known: false,
            modal: None,
            picker: None,
            ask: None,
            focus_mode: false,
            fullscreen: false,
            presenting: None,
        };
        app.view.set_cache_limit(app.cfg.app.cache_mb);
        app.apply_view_config();
        app
    }

    // ---------------------------------------------------------------- events

    fn emit(&mut self, name: &str, data: Value) {
        self.events.push(UiEvent { name: name.into(), data: data.to_string() });
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.emit("toast", json!({"text": text.into()}));
    }

    fn focus(&mut self, what: &str) {
        self.emit("focus", json!({"what": what}));
    }

    pub fn take_events(&mut self) -> Vec<UiEvent> {
        self.view_changes();
        let mut out = std::mem::take(&mut self.first);
        if std::mem::take(&mut self.stale) {
            self.track_section();
            let now = self.ui_state();
            let diff: Map<String, Value> = now.iter().filter(|(k, v)| self.shown.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
            if !diff.is_empty() {
                out.push(UiEvent { name: "state".into(), data: Value::Object(diff).to_string() });
                self.shown = now;
            }
        }
        if std::mem::take(&mut self.view.jumped) {
            out.push(UiEvent { name: "halt".into(), data: "{}".into() });
        }
        out.append(&mut self.events);
        out
    }

    /// Everything the interface shows that is not a list or a dialog.
    fn ui_state(&self) -> Map<String, Value> {
        let v = &self.view;
        let html = self.kind == Kind::Html;
        let path = self.path();
        let name = match &path {
            Some(_) if html && !self.page.title.is_empty() => self.page.title.clone(),
            Some(p) => file_name(p),
            None => String::new(),
        };
        let dir = path.as_deref().and_then(Path::parent).map(home_short).unwrap_or_default();
        let (page, label) = if self.kind == Kind::Pdf { (v.current_page(), v.page_label(v.current_page())) } else { (0, String::new()) };
        let o = v.opts();
        let zoom = if html { self.page.zoom } else { v.zoom() };
        let pop = v.popup_anchor().filter(|_| self.modal.is_none() && self.kind == Kind::Pdf);
        let r = pop.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
        let color = v.picked_color().map(|c| style::hex([c.0, c.1, c.2])).unwrap_or_default();
        let hover = v.hover_link().unwrap_or_default();
        let state = json!({
            "kind": match self.kind { Kind::Empty => "", Kind::Pdf => "pdf", Kind::Html => "html" },
            "name": name,
            "dir": dir,
            "title": if name.is_empty() { "docview".to_string() } else { format!("{name} - docview") },
            "page": page,
            "label": label,
            "pages": v.n_pages(),
            "ratio": v.page_ratio(),
            "progress": (self.page.progress * 100.0).round(),
            "zoom": percent(zoom),
            "fit": v.fit().name(),
            "dual": o.dual,
            "continuous": o.continuous,
            "night": self.cfg.view.night,
            "back": if html { self.page.back } else { v.can_go_back() },
            "forward": if html { self.page.forward } else { v.can_go_forward() },
            "loading": html && self.page.loading,
            "bar": self.cfg.app.topbar && !self.focus_mode,
            "bare": self.focus_mode,
            "side": self.side_open(),
            "tab": self.tab,
            "section": self.section,
            "thumbs": self.thumb_gen,
            "find": self.find_open,
            "findCase": self.find_case,
            "matches": self.find_status(),
            "hover": hover,
            "pop": pop.is_some(),
            "popX": (r.x0 + r.x1) / 2.0,
            "popTop": r.y0,
            "popBottom": r.y1,
            "popColor": color,
        });
        match state {
            Value::Object(m) => m,
            _ => Map::new(),
        }
    }

    fn view_changes(&mut self) {
        for c in self.view.take_changes() {
            self.stale = true;
            match c {
                Change::Find => {}
                Change::Annotations => {
                    self.thumb_gen += 1;
                    self.marks_known = false;
                    if self.side_open() && self.tab == "marks" {
                        self.load_marks();
                    }
                }
                Change::Message(m) => self.toast(m),
                Change::OpenUri(u) => crate::launch_uri(&u),
                Change::OpenFile(f) => self.open_linked(&f),
                Change::Selected(t) => self.emit("copy", json!({"text": t, "primary": true})),
            }
        }
    }

    // ---------------------------------------------------------------- input from Qt

    pub fn key(&mut self, key: i32, mods: u32, on: u8) -> bool {
        let combos = keymap::combos(key, mods);
        let Some(combo) = combos.first().cloned() else { return false };
        let hit = combos.iter().find_map(|c| self.keymap.lookup(c));
        if crate::debug() {
            eprintln!("key {combo} -> {hit:?} (focus {on})");
        }
        if self.modal.is_some() {
            // Dialogs handle their own keys.
            if combo == "Escape" || (self.modal == Some("menu") && hit == Some("menu")) {
                self.close_modal();
                return true;
            }
            return false;
        }
        // Plain typing and the usual editing keys stay with a text field or web page; docview
        // keeps its Ctrl / Alt / F-key commands.
        let plain = !combo.starts_with("Ctrl+") && !combo.starts_with("Alt+") && !(combo.trim_start_matches("Shift+").starts_with('F') && combo.trim_start_matches("Shift+").len() > 1);
        const EDITING: &[&str] = &[
            "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+A", "Ctrl+Z", "Ctrl+Shift+Z", "Ctrl+Y", "Ctrl+Left", "Ctrl+Right", "Ctrl+Backspace",
            "Ctrl+Delete", "Ctrl+Shift+Left", "Ctrl+Shift+Right", "Ctrl+Home", "Ctrl+End",
        ];
        match on {
            focus::TEXT | focus::FIND => {
                if combo == "Escape" {
                    if on == focus::FIND { self.close_find() } else { self.focus("view") }
                    self.stale = true;
                    return true;
                }
                if on == focus::FIND && matches!(combo.as_str(), "Shift+Enter" | "Down" | "Up") {
                    self.run(if combo == "Down" { "find-next" } else { "find-prev" }, "");
                    return true;
                }
                if plain || EDITING.contains(&combo.as_str()) {
                    return false;
                }
            }
            focus::WEB => {
                let ours = combo == "Escape" && (self.find_open || self.focus_mode || self.fullscreen);
                if (plain && !ours) || EDITING.contains(&combo.as_str()) {
                    return false;
                }
            }
            _ => {}
        }
        match hit {
            // The start screen has its own plain keys (arrows, Enter).
            Some(id) if self.kind != Kind::Empty || !plain || applies(id, self.kind) => {
                self.run(id, "");
                true
            }
            _ => false,
        }
    }

    pub fn press(&mut self, clicks: i32, x: f64, y: f64, shift: bool) {
        self.view.press(clicks, x, y, shift);
        self.stale = true;
    }
    pub fn drag_to(&mut self, x: f64, y: f64, x0: f64, y0: f64) {
        self.view.drag_to(x, y, x0, y0);
        self.stale = true;
    }
    pub fn pan_start(&mut self) {
        self.view.pan_start();
    }
    pub fn release(&mut self) {
        self.view.release();
        self.stale = true;
    }
    pub fn hover(&mut self, x: f64, y: f64) -> i32 {
        let before = self.view.hover_link().map(String::from);
        let c = self.view.hover(x, y);
        self.stale |= before.as_deref() != self.view.hover_link();
        c
    }
    pub fn leave(&mut self) {
        self.stale |= self.view.hover_link().is_some();
        self.view.leave();
    }
    pub fn scroll_by(&mut self, dx: f64, dy: f64) -> bool {
        self.stale = true;
        self.view.scroll_by(dx, dy)
    }
    pub fn scroll_to(&mut self, x: f64, y: f64) {
        self.stale = true;
        self.view.scroll_to(x, y);
    }
    pub fn scroll_info(&self) -> Scroll {
        let (x, y, max_x, max_y) = self.view.scroll_info();
        let (view_w, view_h) = self.view.size();
        Scroll { x, y, max_x, max_y, view_w, view_h }
    }
    pub fn autoscroll(&mut self, dt: f64) -> bool {
        let on = self.view.autoscroll(dt);
        self.stale |= on;
        on
    }
    pub fn zoom_live(&mut self, factor: f64, x: f64, y: f64) {
        self.stale = true;
        self.view.zoom_live(factor, x, y);
    }
    pub fn zoom_settle(&mut self) {
        self.view.zoom_settle();
    }
    pub fn resize(&mut self, w: f64, h: f64, scale: f64) {
        self.stale = true;
        self.view.resize(w, h, scale);
    }
    pub fn frame(&mut self) -> Frame {
        self.view.frame()
    }
    pub fn take_dirty(&mut self) -> bool {
        self.view.take_dirty()
    }
    /// Whether there is something new to draw.
    pub fn frame_wanted(&self) -> bool {
        self.view.is_dirty()
    }
    pub fn take_thumbs(&mut self) -> Vec<Pixels> {
        std::mem::take(&mut self.thumbs)
    }
    pub fn textures_lost(&mut self) {
        self.view.textures_lost();
    }

    /// Take what the worker threads sent.
    pub fn pump(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Tile(t) => self.view.on_rendered(t),
                Msg::Thumb(Thumb { req, w, h, data }) => self.thumbs.push(Pixels { id: req, w, h, data }),
                Msg::Found { generation, page, rects } => {
                    self.view.on_found(generation, page, rects);
                    self.stale = true;
                }
                Msg::Marks { generation, marks } => {
                    if generation == self.marks_gen.load(Ordering::SeqCst) {
                        self.marks = marks;
                        self.marks_known = true;
                        self.send_marks();
                    }
                }
            }
        }
    }

    pub fn thumb(&mut self, id: u64, what: &str, width: i32) {
        if let Some(p) = what.strip_prefix("cover/") {
            self.covers.add(id, PathBuf::from(p), width, &self.tx);
        } else if let Some(n) = what.rsplit('/').next().and_then(|n| n.parse().ok()) {
            self.view.renderer().thumb(id, n, width);
        }
    }
    pub fn cancel_thumb(&mut self, id: u64) {
        self.view.renderer().cancel_thumb(id);
    }

    pub fn closing(&mut self) {
        self.save_position();
    }

    // ---------------------------------------------------------------- theme

    pub fn desktop_theme(&mut self, dark: bool) {
        self.desktop.scheme = Some(if dark { 1 } else { 2 });
        self.apply_theme();
    }

    pub fn theme_file_changed(&mut self) {
        self.apply_theme();
    }

    fn apply_theme(&mut self) {
        let t = theme::current(&self.cfg.app.mode, self.desktop, &self.cfg.theme);
        let pal = Palette::from_theme(&t);
        if pal != self.pal {
            self.pal = pal;
            self.send_theme();
        }
    }

    fn send_theme(&mut self) {
        let mut m: Map<String, Value> = self.pal.ui().into_iter().map(|(k, v)| (k.to_string(), Value::String(v))).collect();
        m.insert("dark".into(), self.pal.dark.into());
        m.insert("swatches".into(), self.swatches());
        m.insert("font".into(), self.cfg.app.font.clone().into());
        self.emit("theme", Value::Object(m));
        self.apply_view_colors();
    }

    /// The highlight colors to choose from, each shown once.
    fn swatches(&self) -> Value {
        let mut seen: Vec<Rgb> = Vec::new();
        let mut out = Vec::new();
        // A color picked in the config file is on offer too.
        let chosen = self.cfg.app.highlight.as_str();
        let own = (!HL_COLORS.contains(&chosen)).then_some(chosen);
        for slot in own.into_iter().chain(HL_COLORS.iter().copied()) {
            let Some(rgb) = self.pal.marker(slot) else { continue };
            let current = slot == chosen;
            // Two dots that look the same help nobody.
            if seen.iter().any(|s| near(*s, rgb)) && !current {
                continue;
            }
            seen.push(rgb);
            out.push(json!({"slot": slot, "hex": style::hex(rgb), "name": style::color_name(rgb), "current": current}));
        }
        Value::Array(out)
    }

    fn apply_view_colors(&mut self) {
        let p = &self.pal;
        let colors = Colors { page_edge: style::mix(p.bg, p.fg, 0.14), accent: p.accent, find: p.c[3] };
        let recolor = self.cfg.view.night.then_some(Recolor { bg: p.bg, fg: p.fg });
        let rgb = p.marker(&self.cfg.app.highlight).or_else(|| p.marker("color3")).unwrap_or(p.c[3]);
        self.view.set_colors(colors, recolor);
        self.view.set_highlight_color((rgb[0], rgb[1], rgb[2]));
        self.thumb_gen += 1;
        self.stale = true;
    }

    fn apply_view_config(&mut self) {
        let c = &self.cfg.view;
        self.view.set_opts(Opts { continuous: c.continuous, dual: c.dual, cover: c.cover });
        match Fit::parse(&c.fit) {
            Fit::None => self.view.set_zoom(c.zoom, None),
            f => self.view.set_fit(f),
        }
    }

    fn save_config(&mut self) {
        if let Err(e) = config::save(&self.cfg) {
            self.toast(format!("Could not save settings: {e}"));
        }
    }

    // ---------------------------------------------------------------- documents

    /// The file on screen, PDF or HTML.
    fn path(&self) -> Option<PathBuf> {
        match self.kind {
            Kind::Html => Some(self.page.path.clone()),
            _ => self.view.doc().map(|d| d.path.clone()),
        }
    }

    pub fn open_path(&mut self, path: &Path, password: Option<String>) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if web::is_html(&path) {
            self.open_html(&path);
            return;
        }
        match Doc::open(&path, password.as_deref()) {
            Ok(doc) => {
                self.save_position();
                self.kind = Kind::Pdf;
                self.page = Page::default();
                self.forget_lists();
                let pos = if self.cfg.app.restore_position { self.state.position(&path).cloned() } else { None };
                if let Some(p) = &pos {
                    let cover = self.view.opts().cover;
                    self.view.set_opts(Opts { continuous: p.continuous, dual: p.dual, cover });
                    match (Fit::parse(&p.fit), p.zoom) {
                        (Fit::None, Some(z)) => self.view.set_zoom(z, None),
                        (Fit::None, None) => self.view.set_fit(Fit::Width),
                        (f, _) => self.view.set_fit(f),
                    }
                } else {
                    // New document: back to the configured defaults.
                    self.apply_view_config();
                }
                let rotation = pos.as_ref().map(|p| p.rotation).unwrap_or(0);
                let place = pos.map(|p| Place { page: p.page, y: p.offset });
                self.view.set_doc(Some(doc), None);
                let delta = rotation as i32 - self.view.rotation() as i32;
                if delta != 0 {
                    self.view.rotate(delta);
                }
                if let Some(p) = place {
                    self.view.start_at(p);
                }
                self.opened(&path);
                if self.find_open && !self.find_text.is_empty() {
                    self.view.find(&self.find_text.clone(), self.find_case);
                }
            }
            Err(OpenError::NeedsPassword | OpenError::BadPassword) => {
                let name = file_name(&path);
                let text = if password.is_some() { format!("Wrong password for {name}. Try again:") } else { format!("{name} is password protected.") };
                self.ask = Some(Ask::Password(path));
                self.open_modal("prompt", json!({"text": text, "hidden": true, "hint": "Password"}));
            }
            Err(e) => self.toast(format!("Could not open {}: {e}", home_short(&path))),
        }
    }

    fn open_html(&mut self, path: &Path) {
        self.save_position();
        if !self.engine {
            self.engine = true;
            let import = if self.state.web_imported { None } else { web::import_script() };
            let data = json!({"flags": web::FLAGS, "import": import.unwrap_or_default()});
            self.first.push(UiEvent { name: "web-engine".into(), data: data.to_string() });
        }
        self.view.set_doc(None, None);
        if self.find_open {
            self.close_find();
        }
        let place = if self.cfg.app.restore_position { self.state.web_place(path).cloned() } else { None };
        let zoom = place.as_ref().map_or(1.0, |p| p.zoom.clamp(0.25, 5.0));
        let url = glib::filename_to_uri(path, None).map(|u| u.to_string()).unwrap_or_default();
        self.kind = Kind::Html;
        self.page = Page { path: path.to_path_buf(), url: url.clone(), zoom, loading: true, ..Page::default() };
        self.forget_lists();
        self.emit("web", json!({"cmd": "load", "url": url, "zoom": zoom, "y": place.map_or(0.0, |p| p.y)}));
        self.opened(path);
    }

    /// Common to every kind of document that was just opened.
    fn opened(&mut self, path: &Path) {
        self.state.touch_recent(path);
        self.state.save();
        self.watch(path);
        self.focus("view");
        self.stale = true;
        self.refresh_side();
    }

    fn watch(&mut self, path: &Path) {
        self.seen = stamp(path);
        self.emit("watch", json!({"path": path.to_string_lossy()}));
    }

    fn forget_lists(&mut self) {
        self.outline = None;
        self.closed.clear();
        self.rows.clear();
        self.section = None;
        self.marks.clear();
        self.marks_known = false;
        self.marks_gen.fetch_add(1, Ordering::SeqCst);
        self.thumb_gen += 1;
    }

    fn save_position(&mut self) {
        if self.kind == Kind::Html {
            let p = &self.page;
            let place = WebPlace { y: p.y, zoom: p.zoom, progress: p.progress, at: 0 };
            self.state.set_web_place(&p.path.clone(), place);
        } else if let (Some(doc), Some(place)) = (self.view.doc(), self.view.place()) {
            // A presentation's layout is not how the document is read.
            let (opts, fit, zoom) = self.presenting.unwrap_or((self.view.opts(), self.view.fit(), self.view.zoom()));
            let pos = Position {
                page: place.page,
                offset: place.y,
                zoom: (fit == Fit::None).then_some(zoom),
                fit: fit.name().into(),
                dual: opts.dual,
                continuous: opts.continuous,
                rotation: self.view.rotation(),
                pages: doc.n_pages(),
                at: 0,
            };
            self.state.set_position(&doc.path, pos);
        }
        self.state.save();
    }

    /// The document's file, or something next to it, changed.
    pub fn doc_file_changed(&mut self) {
        let Some(path) = self.path() else { return };
        let now = stamp(&path);
        // None: being rewritten; the next event retries.
        if now.is_none() || now == self.seen || now == self.view.own_save() {
            return;
        }
        self.reload(false);
    }

    fn reload(&mut self, forced: bool) {
        let Some(path) = self.path() else { return };
        self.seen = stamp(&path);
        self.stale = true;
        if self.kind == Kind::Html {
            self.emit("web", json!({"cmd": "reload"}));
        } else if let Some(doc) = self.view.doc() {
            match Doc::open(&path, doc.password.as_deref()) {
                Ok(d) => {
                    self.view.reload(d);
                    self.forget_lists();
                    self.refresh_side();
                }
                Err(e) if forced => return self.toast(format!("Could not reload: {e}")),
                Err(_) => return,
            }
        }
        if forced {
            self.toast("Reloaded");
        }
    }

    /// A link in the document to another file.
    fn open_linked(&mut self, f: &str) {
        let base = self.path().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
        let p = base.join(f);
        if p.exists() {
            crate::spawn_self(&p);
        } else {
            self.toast(format!("Not found: {}", home_short(&p)));
        }
    }

    // ---------------------------------------------------------------- web pages

    /// May the page go to this address? Only local pages load in docview. Web links open in
    /// the browser, local PDFs in a docview window of their own.
    pub fn web_allow(&mut self, url: &str, main_frame: bool) -> bool {
        if !web::is_local(url) {
            if main_frame {
                crate::launch_uri(url);
                self.toast("Opened in your browser");
            }
            return false;
        }
        match web::path_of(url) {
            Some(p) if main_frame && !web::is_html(&p) => {
                if p.is_file() {
                    crate::spawn_self(&p);
                } else {
                    self.toast(format!("Not found: {}", home_short(&p)));
                }
                false
            }
            _ => true,
        }
    }

    fn web_report(&mut self, what: &str, arg: &str) {
        if self.kind != Kind::Html {
            return;
        }
        let v: Value = serde_json::from_str(arg).unwrap_or_default();
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        match what {
            "state" => {
                self.page.title = text("title").trim().to_string();
                self.page.loading = v["loading"].as_bool().unwrap_or(false);
                self.page.back = v["back"].as_bool().unwrap_or(false);
                self.page.forward = v["forward"].as_bool().unwrap_or(false);
                let url = text("url");
                // Following a link to another local page: that is the document now.
                if url != self.page.url && !url.is_empty() {
                    self.page.url = url;
                    if let Some(p) = web::path_of(&self.page.url)
                        && p != self.page.path && p.is_file() {
                            self.save_position();
                            self.page.path = p.clone();
                            (self.page.y, self.page.progress) = (0.0, 0.0);
                            self.forget_lists();
                            self.watch(&p);
                        }
                }
            }
            "scroll" => {
                self.page.y = v["y"].as_f64().unwrap_or(0.0);
                self.page.progress = v["p"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
            }
            "find" => {
                self.page.matches = v["n"].as_u64();
                self.page.active = v["i"].as_u64().unwrap_or(0);
            }
            "headings" => {
                let nodes = v.as_array().into_iter().flatten().enumerate().map(|(i, h)| Node {
                    title: h["t"].as_str().unwrap_or_default().into(),
                    depth: h["d"].as_u64().unwrap_or(0) as usize,
                    page: String::new(),
                    at: None,
                    act: Act::Heading(i),
                });
                self.set_outline(nodes.collect());
                if self.modal == Some("wait-outline") {
                    self.modal = None;
                    self.pick_outline();
                }
            }
            "imported" => {
                self.state.web_imported = true;
                self.state.save();
            }
            "section" => self.section = self.row_of(v.as_u64().unwrap_or(0) as usize),
            "printed" => self.emit("print", json!({"path": text("path"), "temporary": true, "title": self.page.title})),
            "missing" => {
                self.kind = Kind::Empty;
                self.engine = false;
                self.toast("HTML files need Qt WebEngine (package qt6-webengine)");
                self.send_recents();
            }
            _ => {}
        }
        self.stale = true;
    }

    /// Commands for a web page. False: not handled here, so `run` does the usual thing
    /// (window, theme and app commands are the same for both kinds).
    fn run_web(&mut self, id: &str) -> bool {
        let cmd = |a: &mut App, c: &str| a.emit("web", json!({"cmd": c}));
        match id {
            "open-external" => crate::launch_uri(&self.page.url.clone()),
            "print" => {
                let file = std::env::temp_dir().join(format!("docview-print-{}.pdf", std::process::id()));
                self.emit("web", json!({"cmd": "print", "path": file.to_string_lossy()}));
            }
            "properties" => {
                let mut rows = Vec::new();
                if !self.page.title.is_empty() {
                    rows.push(("Title", self.page.title.clone()));
                }
                rows.extend(self.file_rows(&self.page.path));
                self.open_modal("info", json!({"title": "Properties", "rows": rows}));
            }
            "back" | "forward" | "copy" | "select-all" => cmd(self, id),
            "zoom-in" | "zoom-out" | "zoom-reset" => {
                let z = self.page.zoom;
                self.set_zoom(match id {
                    "zoom-in" => WEB_ZOOMS.iter().copied().find(|s| *s > z + 0.001).unwrap_or(5.0),
                    "zoom-out" => WEB_ZOOMS.iter().rev().copied().find(|s| *s < z - 0.001).unwrap_or(0.3),
                    _ => 1.0,
                });
            }
            "outline" => {
                // The headings come from the page: ask, and open the list when they arrive.
                self.modal = Some("wait-outline");
                cmd(self, "headings");
            }
            id if !applies(id, Kind::Html) => {
                let label = commands::get(id).map(|c| c.label.trim_end_matches('…')).unwrap_or(id);
                self.toast(format!("{label}: only for PDFs"));
            }
            _ => return false,
        }
        true
    }

    fn set_zoom(&mut self, z: f64) {
        if self.kind == Kind::Html {
            self.page.zoom = z.clamp(0.25, 5.0);
            self.emit("web", json!({"cmd": "zoom", "zoom": self.page.zoom}));
        } else {
            self.view.set_zoom(z, None);
        }
    }

    // ---------------------------------------------------------------- find

    fn open_find(&mut self) {
        self.find_open = true;
        if self.view.has_selection() {
            let t = self.view.selected_text();
            if t.len() < 200 && !t.contains('\n') {
                self.find_text = t.clone();
                self.emit("find-text", json!({"text": t}));
                self.start_find();
            }
        }
        self.focus("find");
    }

    fn close_find(&mut self) {
        self.find_open = false;
        if self.kind == Kind::Html {
            self.emit("web", json!({"cmd": "find", "text": ""}));
        } else {
            self.view.clear_find();
        }
        self.focus("view");
    }

    fn start_find(&mut self) {
        if self.kind == Kind::Html {
            self.page.matches = None;
            self.emit("web", json!({"cmd": "find", "text": self.find_text, "case": self.find_case}));
        } else {
            self.view.find(&self.find_text.clone(), self.find_case);
        }
    }

    fn find_step(&mut self, dir: i32) {
        if self.kind == Kind::Html {
            self.emit("web", json!({"cmd": "find", "text": self.find_text, "case": self.find_case, "back": dir < 0}));
        } else {
            self.view.find_step(dir);
        }
    }

    fn find_status(&self) -> String {
        if !self.find_open || self.find_text.is_empty() {
            return String::new();
        }
        let (cur, total, running) = match self.kind {
            Kind::Html => (Some(self.page.active as usize).filter(|i| *i > 0), self.page.matches.unwrap_or(0) as usize, self.page.matches.is_none()),
            _ => self.view.find_status(),
        };
        match (cur, total, running) {
            (_, 0, true) => "Searching…".into(),
            (_, 0, false) => "No matches".into(),
            (Some(c), n, r) => format!("{c} of {n}{}", if r { "+" } else { "" }),
            (None, 1, false) => "1 match".into(),
            (None, n, r) => format!("{n}{} matches", if r { "+" } else { "" }),
        }
    }

    // ---------------------------------------------------------------- sidebar

    fn side_open(&self) -> bool {
        self.state.sidebar && self.kind != Kind::Empty && !self.focus_mode
    }

    /// Fill the open sidebar tab.
    fn refresh_side(&mut self) {
        if !self.side_open() {
            return;
        }
        if self.kind == Kind::Html {
            self.tab = "contents";
            self.emit("web", json!({"cmd": "headings"}));
            return;
        }
        self.load_outline();
        // A document without a table of contents shows its pages instead.
        if self.tab == "contents" && self.outline.as_ref().is_none_or(Vec::is_empty) {
            self.tab = "pages";
        }
        self.send_outline();
        if self.tab == "marks" {
            self.load_marks();
        }
    }

    fn load_outline(&mut self) {
        let (None, Some(doc)) = (&self.outline, self.view.doc()) else { return };
        let nodes = doc.outline().into_iter().map(|o| {
            let (page, at) = match &o.target {
                Some(Target::Page { page, y, .. }) => (doc.pages.get(*page).map(|p| p.label.clone()).unwrap_or_default(), Some((*page, y.unwrap_or(0.0)))),
                _ => Default::default(),
            };
            let title = if o.title.trim().is_empty() { "(untitled)".into() } else { crate::pdf::one_line(&o.title) };
            Node { title, depth: o.depth, page, at, act: o.target.map_or(Act::None, Act::Follow) }
        });
        self.set_outline(nodes.collect());
    }

    fn set_outline(&mut self, nodes: Vec<Node>) {
        // Long outlines start folded to their first two levels.
        let same = self.outline.as_ref().is_some_and(|o| o.len() == nodes.len() && o.iter().zip(&nodes).all(|(a, b)| a.title == b.title && a.depth == b.depth));
        if !same {
            let fold = if nodes.len() > 60 { 1 } else { usize::MAX };
            self.closed = (0..nodes.len()).filter(|&i| nodes[i].depth >= fold && nodes.get(i + 1).is_some_and(|n| n.depth > nodes[i].depth)).collect();
        }
        self.outline = Some(nodes);
        self.send_outline();
    }

    fn send_outline(&mut self) {
        let Some(nodes) = &self.outline else { return };
        self.rows.clear();
        let mut hide_below: Option<usize> = None;
        for (i, n) in nodes.iter().enumerate() {
            if hide_below.is_some_and(|d| n.depth > d) {
                continue;
            }
            hide_below = self.closed.contains(&i).then_some(n.depth);
            self.rows.push(i);
        }
        let rows: Value = self
            .rows
            .iter()
            .map(|&i| {
                let n = &nodes[i];
                let kids = nodes.get(i + 1).is_some_and(|k| k.depth > n.depth);
                json!({"t": n.title, "d": n.depth, "p": n.page, "kids": kids, "open": !self.closed.contains(&i)})
            })
            .collect();
        self.emit("outline", rows);
        self.stale = true;
    }

    /// The sidebar row that shows outline entry `i`: its own, or that of the folded entry it is in.
    fn row_of(&self, i: usize) -> Option<usize> {
        self.rows.partition_point(|&r| r <= i).checked_sub(1)
    }

    /// Which section is being read (web pages report theirs).
    fn track_section(&mut self) {
        if self.kind != Kind::Pdf || !self.side_open() || self.tab != "contents" {
            return;
        }
        let (Some(nodes), Some(p)) = (&self.outline, self.view.reading_point()) else { return };
        let mut best: Option<(usize, (usize, f64))> = None;
        for (i, n) in nodes.iter().enumerate() {
            if let Some(at) = n.at
                && at <= (p.page, p.y) && best.is_none_or(|b| at >= b.1) {
                    best = Some((i, at));
                }
        }
        self.section = best.and_then(|(i, _)| self.row_of(i));
    }

    /// Collect the document's highlights on a thread of their own (a long book takes a while).
    fn load_marks(&mut self) {
        let Some(doc) = self.view.doc() else { return };
        if self.marks_known {
            return self.send_marks();
        }
        let generation = self.marks_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let (path, password, tx, flag) = (doc.path.clone(), doc.password.clone(), self.tx.clone(), self.marks_gen.clone());
        let _ = std::thread::Builder::new().name("marks".into()).spawn(move || {
            let mut marks = Vec::new();
            if let Ok(d) = crate::pdf::open_raw(&path, password.as_deref()) {
                for i in 0..d.n_pages() {
                    if flag.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    if let Some(p) = d.page(i) {
                        marks.extend(crate::pdf::marks_with_text(&p).into_iter().map(|(r, t, c)| (i as usize, r, t, c)));
                    }
                }
            }
            marks.sort_by(|a, b| (a.0, a.1.y0).partial_cmp(&(b.0, b.1.y0)).unwrap_or(std::cmp::Ordering::Equal));
            render::send(&tx, Msg::Marks { generation, marks });
        });
    }

    fn mark_label(text: &str) -> String {
        if text.is_empty() { "(no text)".into() } else { text.chars().take(160).collect() }
    }

    fn send_marks(&mut self) {
        let rows: Value = self
            .marks
            .iter()
            .map(|(p, _, t, c)| json!({"t": Self::mark_label(t), "p": self.view.page_label(*p), "c": style::hex([c.0, c.1, c.2])}))
            .collect();
        self.emit("marks", rows);
        if self.modal == Some("wait-marks") {
            self.modal = None;
            self.pick_mark();
        }
    }

    // ---------------------------------------------------------------- dialogs

    fn open_modal(&mut self, kind: &'static str, mut data: Value) {
        data["kind"] = kind.into();
        self.modal = Some(kind);
        self.stale = true;
        self.emit("modal", data);
    }

    fn close_modal(&mut self) {
        self.modal = None;
        self.picker = None;
        self.ask = None;
        self.stale = true;
        self.emit("modal", json!({"kind": ""}));
        self.focus("view");
    }

    fn open_picker(&mut self, items: Vec<Item>, placeholder: &str, limit: usize) {
        let p = Picker::new(items, limit);
        self.open_modal("picker", json!({"hint": placeholder, "items": p.json()}));
        self.picker = Some(p);
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Run(id) => self.run(id, ""),
            Act::Open(p) => self.open_path(&p, None),
            Act::Follow(t) => self.view.follow(t),
            Act::Heading(i) => self.emit("web", json!({"cmd": "go", "i": i})),
            Act::Fit(f) => self.view.set_fit(f),
            Act::Zoom(z) => self.set_zoom(z),
            Act::Mark(page, r) => self.view.reveal_rect(page, r),
            Act::Color(slot) => self.set_highlight_color(&slot),
            Act::None => {}
        }
    }

    /// (recent file, "Page 26 of 80") for files that still exist, without the open one.
    fn recents(&self) -> Vec<(PathBuf, String)> {
        let cur = self.path();
        self.state
            .recent_existing()
            .into_iter()
            .filter(|p| Some(p) != cur.as_ref())
            .map(|p| {
                let place = match (self.state.position(&p), self.state.web_place(&p)) {
                    (Some(x), _) if x.pages > 1 => format!("Page {} of {}", x.page + 1, x.pages),
                    (Some(x), _) if x.page > 0 => format!("Page {}", x.page + 1),
                    (_, Some(w)) if w.progress >= 0.01 => format!("{} read", percent(w.progress)),
                    _ => String::new(),
                };
                (p, place)
            })
            .collect()
    }

    fn send_recents(&mut self) {
        let rows: Value = self
            .recents()
            .into_iter()
            .take(12)
            .map(|(p, place)| {
                json!({"path": p.to_string_lossy(), "name": file_name(&p), "dir": p.parent().map(home_short), "place": place, "html": web::is_html(&p)})
            })
            .collect();
        self.emit("recents", rows);
    }

    fn pick_recent(&mut self) {
        let icon = |p: &Path| if web::is_html(p) { "web" } else { "file" };
        let items: Vec<Item> = self.recents().into_iter().map(|(p, place)| Item::new(home_short(&p), Act::Open(p.clone())).icon(icon(&p)).hint(place)).collect();
        if items.is_empty() {
            return self.toast("No recent documents");
        }
        self.open_picker(items, "Open recent…", 60);
    }

    fn pick_outline(&mut self) {
        let items: Vec<Item> = self
            .outline
            .iter()
            .flatten()
            .map(|n| Item::new(n.title.clone(), n.act.clone()).hint(n.page.clone()).depth(n.depth))
            .collect();
        if items.is_empty() {
            return self.toast("This document has no sections");
        }
        self.open_picker(items, "Go to section…", 400);
    }

    fn pick_mark(&mut self) {
        let items: Vec<Item> = self
            .marks
            .iter()
            .map(|(p, r, t, c)| Item::new(Self::mark_label(t), Act::Mark(*p, *r)).hint(self.view.page_label(*p)).color(style::hex([c.0, c.1, c.2])))
            .collect();
        if items.is_empty() {
            return self.toast("No highlights in this document");
        }
        self.open_picker(items, "Go to highlight…", 500);
    }

    fn pick_link(&mut self) {
        let items: Vec<Item> = self
            .view
            .visible_links()
            .into_iter()
            .map(|(link, text)| {
                let to = match &link.target {
                    Target::Uri(u) => u.clone(),
                    Target::File(f) => f.clone(),
                    Target::Page { page, .. } => format!("page {}", self.view.page_label(*page)),
                };
                let act = Act::Follow(link.target);
                if text.is_empty() { Item::new(to, act) } else { Item::new(text, act).hint(to) }
            })
            .collect();
        if items.is_empty() {
            return self.toast("No links on this page");
        }
        self.open_picker(items, "Follow a link…", 200);
    }

    fn pick_zoom(&mut self) {
        let mut items = Vec::new();
        if self.kind == Kind::Pdf {
            items.push(Item::new("Fit width", Act::Fit(Fit::Width)).icon("fit-width"));
            items.push(Item::new("Fit page", Act::Fit(Fit::Page)).icon("fit-page"));
        }
        items.extend([50, 75, 100, 125, 150, 200, 300, 400].map(|z| Item::new(format!("{z}%"), Act::Zoom(z as f64 / 100.0))));
        self.open_picker(items, "Zoom (type a percentage)…", 60);
        if let Some(p) = &mut self.picker {
            p.free_zoom = true;
        }
    }

    fn pick_color(&mut self) {
        let items = self
            .swatches()
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                let text = |k: &str| s[k].as_str().unwrap_or_default().to_string();
                Item::new(text("name"), Act::Color(text("slot"))).color(text("hex")).hint(if s["current"] == true { "current" } else { "" })
            })
            .collect();
        self.open_picker(items, "Highlight color…", 60);
    }

    fn set_highlight_color(&mut self, slot: &str) {
        self.cfg.app.highlight = slot.to_string();
        self.save_config();
        self.send_theme();
    }

    fn palette(&mut self) {
        let mut items: Vec<Item> = COMMANDS
            .iter()
            .filter(|c| !c.hidden && c.id != "palette" && applies(c.id, self.kind))
            .map(|c| Item::new(c.label, Act::Run(c.id)).icon(c.icon.unwrap_or("")).hint(self.keymap.first_key(c).map(|k| keymap::pretty(&k)).unwrap_or_default()))
            .collect();
        items.extend(self.recents().into_iter().take(10).map(|(p, _)| Item::new(format!("Recent: {}", home_short(&p)), Act::Open(p)).icon("recent")));
        self.open_picker(items, "Type a command…", 80);
    }

    fn menu(&mut self) {
        let mut rows = Vec::new();
        for section in commands::MENU {
            let mut gap = !rows.is_empty();
            for c in section.iter().filter(|id| applies(id, self.kind)).filter_map(|id| commands::get(id)) {
                let on = match c.id {
                    "continuous" => self.view.opts().continuous,
                    "cover" => self.view.opts().cover,
                    "focus" => self.focus_mode,
                    _ => false,
                };
                let label = c.label.strip_prefix("Toggle ").unwrap_or(c.label);
                let mut label = label.split(" (").next().unwrap_or(label).to_string();
                label[..1].make_ascii_uppercase();
                let key = self.keymap.first_key(c).map(|k| keymap::pretty(&k)).unwrap_or_default();
                rows.push(json!({"id": c.id, "label": label, "key": key, "icon": c.icon.unwrap_or(""), "on": on, "gap": std::mem::take(&mut gap)}));
            }
        }
        self.open_modal("menu", json!({"rows": rows}));
    }

    fn shortcuts(&mut self) {
        let mut sections: Vec<(&str, Vec<(String, String)>)> = Vec::new();
        for c in COMMANDS {
            let keys = self.keymap.keys_for(c);
            if keys.is_empty() {
                continue;
            }
            let row = (c.label.trim_end_matches('…').to_string(), keys.iter().map(|k| keymap::pretty(k)).collect::<Vec<_>>().join("  "));
            match sections.iter_mut().find(|s| s.0 == c.group) {
                Some(s) => s.1.push(row),
                None => sections.push((c.group, vec![row])),
            }
        }
        let mouse = [
            ("Select text", "Drag"),
            ("Select word / line", "Double / triple click"),
            ("Extend selection", "Shift+Click"),
            ("Change a highlight", "Click it"),
            ("Zoom", "Ctrl+Wheel or pinch"),
            ("Pan", "Middle-drag"),
        ];
        sections.push(("Mouse", mouse.map(|(a, b)| (a.to_string(), b.to_string())).to_vec()));
        let note = format!("Change any of these in {} under [keys], e.g. highlight = \"Ctrl+H\"", config::path().map(|p| home_short(&p)).unwrap_or_default());
        self.open_modal("shortcuts", json!({"sections": sections, "note": note}));
    }

    fn settings_data(&self) -> Value {
        let c = &self.cfg;
        json!({
            "continuous": c.view.continuous, "dual": c.view.dual, "cover": c.view.cover, "night": c.view.night,
            "topbar": c.app.topbar, "restore": c.app.restore_position, "mode": c.app.mode, "fit": c.view.fit,
            "note": format!("More options in {}", config::path().map(|p| home_short(&p)).unwrap_or_default()),
        })
    }

    /// One change from the settings box: "night=true", "mode=light".
    fn set(&mut self, arg: &str) {
        let Some((key, value)) = arg.split_once('=') else { return };
        let on = value == "true";
        match key {
            "continuous" => self.cfg.view.continuous = on,
            "dual" => self.cfg.view.dual = on,
            "cover" => self.cfg.view.cover = on,
            "night" => self.cfg.view.night = on,
            "topbar" => self.cfg.app.topbar = on,
            "restore" => self.cfg.app.restore_position = on,
            "mode" => self.cfg.app.mode = value.into(),
            "fit" => (self.cfg.view.fit, self.cfg.view.zoom) = (value.into(), 1.0),
            "highlight" => self.cfg.app.highlight = value.into(),
            _ => return,
        }
        match key {
            "continuous" | "dual" | "cover" => {
                let c = &self.cfg.view;
                self.view.set_opts(Opts { continuous: c.continuous, dual: c.dual, cover: c.cover });
            }
            "night" => self.apply_view_colors(),
            "mode" => self.apply_theme(),
            "highlight" => self.send_theme(),
            _ => {}
        }
        self.save_config();
        self.emit("settings", self.settings_data());
    }

    fn file_rows(&self, p: &Path) -> Vec<(&'static str, String)> {
        let mut rows = Vec::new();
        if let Ok(m) = std::fs::metadata(p) {
            let kb = m.len() as f64 / 1024.0;
            rows.push(("File size", if kb < 1024.0 { format!("{kb:.0} KB") } else { format!("{:.1} MB", kb / 1024.0) }));
        }
        rows.push(("Location", home_short(p)));
        rows
    }

    fn properties(&mut self) {
        let Some(d) = self.view.doc() else { return };
        let get = |o: Option<glib::GString>| o.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let size = d.pages.first().map(|p| format!("{:.0} × {:.0} mm", p.w / 72.0 * 25.4, p.h / 72.0 * 25.4));
        let mut rows: Vec<(&str, String)> = [
            ("Title", d.title.clone()),
            ("Author", get(d.inner.author())),
            ("Subject", get(d.inner.subject())),
            ("Pages", Some(d.n_pages().to_string())),
            ("Page size", size),
            ("Format", get(d.inner.pdf_version_string())),
            ("Producer", get(d.inner.producer())),
            ("Creator", get(d.inner.creator())),
        ]
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect();
        rows.extend(self.file_rows(&d.path));
        self.open_modal("info", json!({"title": "Properties", "rows": rows}));
    }

    // ---------------------------------------------------------------- commands

    fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.emit("fullscreen", json!({"on": on}));
    }

    /// Fullscreen, no bars, one page at a time fitted to the screen. Again (or Escape) restores.
    fn toggle_presentation(&mut self) {
        let page = self.view.current_page();
        match self.presenting.take() {
            Some((opts, fit, zoom)) => {
                self.set_fullscreen(false);
                self.focus_mode = false;
                self.view.set_opts(opts);
                match fit {
                    Fit::None => self.view.set_zoom(zoom, None),
                    f => self.view.set_fit(f),
                }
                self.view.next_page(0);
            }
            None => {
                self.presenting = Some((self.view.opts(), self.view.fit(), self.view.zoom()));
                self.set_fullscreen(true);
                self.focus_mode = true;
                let o = self.view.opts();
                self.view.set_opts(Opts { continuous: false, dual: false, ..o });
                self.view.set_fit(Fit::Page);
                self.view.start_at(Place { page, y: 0.0 });
                self.toast("Space or arrows to move, Esc to leave");
            }
        }
    }

    fn glide(&mut self, dx: f64, dy: f64) {
        let dir = dy.signum() as i32;
        if dy == 0.0 || !self.view.flip_at_edge(dir) {
            self.emit("glide", json!({"dx": dx, "dy": dy}));
        }
    }

    /// Messages from the interface that carry a value. Everything a user can ask for by name
    /// is a command below.
    fn message(&mut self, id: &str, arg: &str) -> bool {
        let row = || arg.parse::<usize>().unwrap_or(usize::MAX);
        match id {
            "start" => {
                self.send_theme();
                self.emit("tips", self.tips());
                if let Some(d) = theme::wal_dir() {
                    self.emit("watch-theme", json!({"dir": d.to_string_lossy()}));
                }
                if let Some(f) = self.file.take() {
                    self.open_path(&f, None);
                }
                // Nothing to open, or it did not open (missing, or waiting for its password).
                if self.kind == Kind::Empty {
                    self.send_recents();
                }
            }
            "open-path" => self.open_path(Path::new(arg), None),
            "set" => self.set(arg),
            "goto" => match self.view.doc().and_then(|d| d.find_page(arg)) {
                Some(p) => {
                    self.view.go_to_page(p);
                    self.focus("view");
                }
                None => self.toast("No such page"),
            },
            "show-page" => self.view.go_to_page(row()),
            "tab" => {
                self.tab = match arg {
                    "pages" => "pages",
                    "marks" => "marks",
                    _ => "contents",
                };
                self.state.sidebar = true;
                if self.tab == "marks" {
                    self.load_marks();
                }
            }
            "outline-go" => {
                if let Some(act) = self.rows.get(row()).and_then(|&i| self.outline.as_ref()?.get(i)).map(|n| n.act.clone()) {
                    self.act(act);
                }
            }
            "outline-fold" => {
                if let Some(&i) = self.rows.get(row()) {
                    if !self.closed.remove(&i) {
                        self.closed.insert(i);
                    }
                    self.send_outline();
                }
            }
            "mark-go" => {
                if let Some((p, r)) = self.marks.get(row()).map(|m| (m.0, m.1)) {
                    self.view.reveal_rect(p, r);
                }
            }
            "find-text" => {
                self.find_text = arg.to_string();
                self.start_find();
            }
            "find-case" => {
                self.find_case = !self.find_case;
                self.start_find();
            }
            "color" => {
                // From the selection's popup: highlight in this color, and remember it.
                if let Some(c) = self.pal.marker(arg) {
                    let recolor = self.view.picked_color().is_some();
                    self.view.highlight(Some((c[0], c[1], c[2])));
                    if !recolor && self.cfg.app.highlight != arg {
                        self.set_highlight_color(arg);
                    }
                }
            }
            "picker-filter" => {
                if let Some(p) = &mut self.picker {
                    p.filter(arg);
                    let items = p.json();
                    self.emit("picker", items);
                }
            }
            "picker-pick" => {
                let act = self.picker.as_ref().and_then(|p| p.act(row()));
                if let Some(act) = act {
                    self.close_modal();
                    self.act(act);
                }
            }
            "picker-enter" => {
                let zoom = arg.trim().trim_end_matches('%').trim().parse::<f64>().ok().filter(|z| *z > 0.0);
                if let (Some(z), true) = (zoom, self.picker.as_ref().is_some_and(|p| p.free_zoom)) {
                    self.close_modal();
                    self.set_zoom(z / 100.0);
                }
            }
            "answer" => {
                let ask = self.ask.take();
                self.close_modal();
                match ask {
                    Some(Ask::Password(p)) => self.open_path(&p, Some(arg.to_string())),
                    Some(Ask::Page) => return self.message("goto", arg),
                    None => {}
                }
            }
            "modal-close" => self.close_modal(),
            "fullscreen-is" => self.fullscreen = arg == "true",
            "say" => self.toast(arg),
            "copy-text" => self.emit("copy", json!({"text": arg})),
            id if id.starts_with("web-") => self.web_report(&id[4..], arg),
            _ => return false,
        }
        true
    }

    /// Command labels with their first key, for tooltips.
    fn tips(&self) -> Value {
        COMMANDS
            .iter()
            .map(|c| {
                let label = c.label.trim_end_matches('…');
                let key = self.keymap.first_key(c).map(|k| keymap::pretty(&k)).unwrap_or_default();
                (c.id.to_string(), json!({"label": label, "key": key}))
            })
            .collect::<Map<_, _>>()
            .into()
    }

    pub fn run(&mut self, id: &str, arg: &str) {
        if crate::debug() && id != "web-scroll" {
            eprintln!("run {id} {}", arg.chars().take(80).collect::<String>());
        }
        self.stale = true;
        if self.message(id, arg) || (self.kind == Kind::Html && self.run_web(id)) {
            return;
        }
        let has = self.kind == Kind::Pdf;
        let any = self.kind != Kind::Empty;
        match id {
            "open" => {
                let dir = self.path().and_then(|p| p.parent().map(Path::to_path_buf));
                self.emit("choose", json!({"dir": dir.map(|d| d.to_string_lossy().into_owned())}));
            }
            "open-recent" => self.pick_recent(),
            "reload" => self.reload(true),
            "print" if has => {
                if let Some(d) = self.view.doc() {
                    self.emit("print", json!({"path": d.path.to_string_lossy(), "temporary": false, "title": file_name(&d.path)}));
                }
            }
            "copy-path" => {
                if let Some(p) = self.path() {
                    self.emit("copy", json!({"text": p.to_string_lossy()}));
                    self.toast("Path copied");
                }
            }
            "properties" => self.properties(),
            "close" => self.emit("close", Value::Null),
            "sidebar" if any => {
                self.state.sidebar = !self.side_open();
                self.focus_mode &= !self.state.sidebar;
                self.refresh_side();
            }
            "goto-page" if has => {
                if self.cfg.app.topbar && !self.focus_mode {
                    self.focus("page");
                } else {
                    self.ask = Some(Ask::Page);
                    self.open_modal("prompt", json!({"text": "Go to page", "hidden": false, "hint": format!("1 to {}", self.view.n_pages())}));
                }
            }
            "outline" if has => {
                self.load_outline();
                self.pick_outline();
            }
            "next-page" => self.view.next_page(1),
            "prev-page" => self.view.next_page(-1),
            "first-page" if has => self.view.go_to_page(0),
            "last-page" if has => self.view.go_to_page(self.view.n_pages().saturating_sub(1)),
            "back" => self.view.history(false),
            "forward" => self.view.history(true),
            "scroll-down" => self.glide(0.0, 72.0),
            "scroll-up" => self.glide(0.0, -72.0),
            "scroll-left" => self.glide(-72.0, 0.0),
            "scroll-right" => self.glide(72.0, 0.0),
            "screen-down" | "screen-up" => {
                let h = self.view.size().1;
                let step = (h - 56.0).max(h * 0.5);
                self.glide(0.0, if id == "screen-down" { step } else { -step });
            }
            "zoom-in" => self.view.zoom_step(1),
            "zoom-out" => self.view.zoom_step(-1),
            "zoom-reset" => self.view.zoom_step(0),
            "zoom-pick" if any => self.pick_zoom(),
            "fit-width" => self.view.set_fit(if self.view.fit() == Fit::Width { Fit::None } else { Fit::Width }),
            "fit-page" => self.view.set_fit(if self.view.fit() == Fit::Page { Fit::None } else { Fit::Page }),
            "continuous" | "dual" | "cover" => {
                let mut o = self.view.opts();
                match id {
                    "continuous" => o.continuous = !o.continuous,
                    "dual" => o.dual = !o.dual,
                    _ => o.cover = !o.cover,
                }
                self.view.set_opts(o);
                let c = &mut self.cfg.view;
                (c.continuous, c.dual, c.cover) = (o.continuous, o.dual, o.cover);
                self.save_config();
            }
            "night" => {
                self.cfg.view.night = !self.cfg.view.night;
                self.save_config();
                self.apply_view_colors();
            }
            "rotate-right" | "rotate-left" if has => {
                self.view.rotate(if id == "rotate-right" { 90 } else { -90 });
                self.thumb_gen += 1;
            }
            "presentation" if has => self.toggle_presentation(),
            "links" if has => self.pick_link(),
            "focus" => {
                self.focus_mode = !self.focus_mode;
                if !self.focus_mode {
                    self.refresh_side();
                }
            }
            "topbar" => {
                self.cfg.app.topbar = self.focus_mode || !self.cfg.app.topbar;
                self.focus_mode = false;
                self.save_config();
            }
            "theme-mode" => {
                let next = match self.cfg.app.mode.as_str() {
                    "system" => "light",
                    "light" => "dark",
                    _ => "system",
                };
                self.cfg.app.mode = next.into();
                self.save_config();
                self.apply_theme();
                self.toast(format!("Color mode: {next}"));
            }
            "fullscreen" => self.set_fullscreen(!self.fullscreen),
            "find" if any => self.open_find(),
            "find-next" | "find-prev" if any => {
                if self.find_open {
                    self.find_step(if id == "find-next" { 1 } else { -1 });
                } else {
                    self.open_find();
                }
            }
            "copy" => {
                let t = self.view.selected_text();
                if !t.is_empty() {
                    self.emit("copy", json!({"text": t}));
                    self.toast("Copied");
                }
            }
            "select-all" if has => self.view.select_page(),
            "highlight" if has => {
                if !self.view.highlight(None) {
                    self.toast("Select some text to highlight");
                }
            }
            "unhighlight" if has => {
                if !self.view.remove_highlight() {
                    self.toast("No highlight here: click one or select over it first");
                }
            }
            "highlight-color" => self.pick_color(),
            "undo" | "redo" if has => {
                if !self.view.undo(id == "redo") {
                    self.toast(format!("Nothing to {id}"));
                }
            }
            "highlights" if has => {
                self.modal = Some("wait-marks");
                self.load_marks();
            }
            "escape" => {
                if self.presenting.is_some() {
                    self.toggle_presentation();
                } else if self.find_open {
                    self.close_find();
                } else if self.view.clear_selection() {
                } else if self.focus_mode {
                    self.run("focus", "");
                } else if self.fullscreen {
                    self.set_fullscreen(false);
                }
            }
            "menu" => self.menu(),
            "palette" => self.palette(),
            "settings" => self.open_modal("settings", self.settings_data()),
            "shortcuts" => self.shortcuts(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app on the sample PDF. Settings and state live in a scratch directory.
    fn app() -> App {
        static DIR: std::sync::Once = std::sync::Once::new();
        DIR.call_once(|| {
            let d = std::env::temp_dir().join(format!("docview-app-test-{}", std::process::id()));
            // SAFETY: before any test in this process reads these.
            unsafe {
                for k in ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"] {
                    std::env::set_var(k, &d);
                }
            }
        });
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.pdf");
        let mut a = App::new(Config::default(), Some(file));
        a.run("start", "");
        a.resize(900.0, 700.0, 1.0);
        a.take_events();
        a
    }

    fn state(a: &App, k: &str) -> Value {
        a.shown[k].clone()
    }

    #[test]
    fn every_command_is_handled() {
        // A command that no arm of `run` knows would do nothing at all: look for its name.
        let src = include_str!("app.rs");
        let body = &src[src.find("fn run_web").unwrap()..src.find("mod tests").unwrap()];
        for c in COMMANDS {
            assert!(body.contains(&format!("\"{}\"", c.id)), "{} is not dispatched", c.id);
        }
    }

    #[test]
    fn only_changes_are_sent() {
        let mut a = app();
        a.run("next-page", "");
        let ev = a.take_events();
        let st = ev.iter().find(|e| e.name == "state").unwrap();
        assert!(st.data.contains("\"page\":1") && !st.data.contains("\"pages\""), "{}", st.data);
        a.run("nonsense", "");
        assert!(a.take_events().is_empty());
    }

    #[test]
    fn keys_go_where_the_focus_is() {
        let mut a = app();
        let (n, f) = ('N' as i32, 'F' as i32);
        assert!(a.key(n, 0, 0));
        assert!(!a.key(n, 0, focus::TEXT));
        assert!(a.key(f, keymap::CTRL, focus::TEXT));
        a.take_events();
        assert_eq!(state(&a, "find"), true);
        assert!(a.key(0x0100_0000, 0, focus::FIND));
        a.take_events();
        assert_eq!(state(&a, "find"), false);
        // A dialog keeps every key but Escape.
        a.run("settings", "");
        assert!(!a.key(n, 0, 0) && a.key(0x0100_0000, 0, 0) && a.modal.is_none());
    }

    #[test]
    fn web_links_never_load_here() {
        let mut a = app();
        assert!(!a.web_allow("https://example.invalid/", false));
        assert!(a.web_allow("about:blank", true));
        assert!(a.web_allow("file:///nonexistent/x.html", true));
        assert!(!a.web_allow("file:///nonexistent/x.pdf", true));
    }

    #[test]
    fn typed_zoom_works_in_the_picker() {
        let mut a = app();
        a.run("zoom-pick", "");
        a.run("picker-enter", "133%");
        a.take_events();
        assert_eq!(state(&a, "zoom"), "133%");
        assert!(a.modal.is_none());
    }

    #[test]
    fn folded_sections_show_as_their_parent() {
        let mut a = app();
        let node = |d| Node { title: format!("t{d}"), depth: d, page: String::new(), at: None, act: Act::None };
        a.set_outline([0, 1, 1, 0, 1].map(node).into());
        assert_eq!(a.rows, [0, 1, 2, 3, 4]);
        a.run("outline-fold", "0");
        assert_eq!(a.rows, [0, 3, 4]);
        assert_eq!((a.row_of(2), a.row_of(4)), (Some(0), Some(2)));
    }
}
