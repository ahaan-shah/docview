//! The document view, without any toolkit: layout (layout.rs), scroll position, selection,
//! links, search, highlights and which tiles to show. The Qt side forwards input here and
//! draws the `Frame` it gets back. Nothing polls: work happens on input and tile arrival.

use crate::bridge::ffi::{Fill, Frame, Quad, TileData};
use crate::layout::{self, Bx, Fit, Opts, MARGIN, PX_PER_PT};
use crate::pdf::{self, Doc, Rect, SelStyle, Target};
use crate::render::{self, Job, Msg, Recolor, Rendered, Renderer, TileKey, TILE};
use crate::style::Rgb;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Color = (u8, u8, u8);

/// What happened, for the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Find,
    Message(String),
    /// A highlight was added or removed (file saved).
    Annotations,
    OpenFile(String),
    OpenUri(String),
    /// Text was selected (for the primary selection).
    Selected(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub page_edge: Rgb,
    pub accent: Rgb,
    pub find: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DocPoint {
    pub page: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug)]
struct Selection {
    start: DocPoint,
    end: DocPoint,
    style: SelStyle,
}

/// A saved place (for back / forward and remembered positions).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub page: usize,
    /// Points from the page top at the top of the view.
    pub y: f64,
}

#[derive(Clone, Debug)]
enum Edit {
    Added { page: usize, rects: Vec<Rect>, color: Color },
    Removed { page: usize, items: Vec<(Vec<Rect>, Color)> },
}

struct Tile {
    id: u64,
    w: i32,
    h: i32,
    bytes: usize,
    used: u64,
    generation: u64,
}

#[derive(Default)]
struct Find {
    needle: String,
    case: bool,
    per_page: Vec<Vec<Rect>>,
    searched: usize,
    total: usize,
    current: Option<(usize, usize)>,
    start_page: usize,
    running: bool,
}

#[derive(Default)]
struct Drag {
    active: bool,
    start: (f64, f64),
    last: (f64, f64),
    moved: bool,
    style: Option<SelStyle>,
    on_link: Option<Target>,
    pan: Option<(f64, f64)>,
}

/// Pointer shapes, as the Qt side numbers them.
pub mod cursor {
    pub const ARROW: i32 = 0;
    pub const TEXT: i32 = 1;
    pub const HAND: i32 = 2;
}

type PageMarks = Rc<Vec<(Rect, Vec<Rect>, Color)>>;

pub struct View {
    doc: Option<Rc<Doc>>,
    zoom: f64,
    fit: Fit,
    opts: Opts,
    night: Option<Recolor>,
    colors: Colors,
    /// Clockwise rotation of every page, in degrees.
    rotation: u32,
    /// Page sizes in points as displayed (rotated).
    sizes: Vec<(f64, f64)>,
    layout: layout::Layout,
    cur_row: usize,
    vw: f64,
    vh: f64,
    /// Device pixels per logical pixel.
    scale: f64,
    sx: f64,
    sy: f64,
    tiles: HashMap<TileKey, Tile>,
    tile_bytes: usize,
    cache_limit: usize,
    next_id: u64,
    /// Tiles to hand to the GPU, and textures to free, with the next frame.
    add: Vec<TileData>,
    drop: Vec<u64>,
    frame: u64,
    generation: u64,
    /// Tiles of a page rendered before this generation are redrawn (after an annotation edit).
    page_gen: HashMap<u32, u64>,
    last_jobs: Vec<Job>,
    /// A pinch or Ctrl+wheel zoom is going on: stretch the tiles there are, render when it ends.
    zooming: bool,
    sel: Option<Selection>,
    sel_rects: Vec<(usize, Vec<Rect>)>,
    find: Find,
    find_gen: Arc<AtomicU64>,
    links: HashMap<usize, Rc<Vec<pdf::Link>>>,
    marks: HashMap<usize, PageMarks>,
    /// The highlight that was clicked: page and index in its marks.
    picked: Option<(usize, usize)>,
    back: Vec<Place>,
    forward: Vec<Place>,
    drag: Drag,
    flip_accum: f64,
    flip_block: Option<Instant>,
    /// Went to a place of its own: scrolling still under way must end, or the view drifts off it.
    pub jumped: bool,
    /// Place to restore once the view has a size.
    pending_place: Option<Place>,
    undo: Vec<Vec<Edit>>,
    redo: Vec<Vec<Edit>>,
    last_click: Option<DocPoint>,
    hover_link: Option<String>,
    highlight: Color,
    /// (mtime, len) of the file right after our own save, so the watcher can ignore it.
    own_save: Option<(std::time::SystemTime, u64)>,
    renderer: Renderer,
    tx: Sender<Msg>,
    changes: Vec<Change>,
    dirty: bool,
}

const fn argb(a: u8, c: Rgb) -> u32 {
    ((a as u32) << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32
}

impl View {
    pub fn new(tx: Sender<Msg>) -> View {
        View {
            doc: None,
            zoom: 1.0,
            fit: Fit::Width,
            opts: Opts { continuous: true, dual: false, cover: true },
            night: None,
            colors: Colors { page_edge: [60; 3], accent: [97, 175, 239], find: [229, 192, 123] },
            rotation: 0,
            sizes: Vec::new(),
            layout: layout::Layout::default(),
            cur_row: 0,
            vw: 0.0,
            vh: 0.0,
            scale: 1.0,
            sx: 0.0,
            sy: 0.0,
            tiles: HashMap::new(),
            tile_bytes: 0,
            cache_limit: 48 << 20,
            next_id: 1,
            add: Vec::new(),
            drop: Vec::new(),
            frame: 0,
            generation: 0,
            page_gen: HashMap::new(),
            last_jobs: Vec::new(),
            zooming: false,
            sel: None,
            sel_rects: Vec::new(),
            find: Find::default(),
            find_gen: Arc::new(AtomicU64::new(0)),
            links: HashMap::new(),
            marks: HashMap::new(),
            picked: None,
            back: Vec::new(),
            forward: Vec::new(),
            drag: Drag::default(),
            flip_accum: 0.0,
            flip_block: None,
            jumped: false,
            pending_place: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_click: None,
            hover_link: None,
            highlight: (224, 175, 104),
            own_save: None,
            renderer: Renderer::new(tx.clone()),
            tx,
            changes: Vec::new(),
            dirty: true,
        }
    }

    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Whether the view needs a new frame (cleared by asking).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn emit(&mut self, c: Change) {
        self.changes.push(c);
    }

    // ---------------------------------------------------------------- document

    pub fn doc(&self) -> Option<Rc<Doc>> {
        self.doc.clone()
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    fn clear_tiles(&mut self) {
        self.drop.extend(self.tiles.values().map(|t| t.id));
        self.add.clear();
        self.tiles.clear();
        self.tile_bytes = 0;
        self.last_jobs.clear();
        self.dirty = true;
    }

    /// The scene graph lost its textures (window hidden or GPU reset): render again.
    pub fn textures_lost(&mut self) {
        self.clear_tiles();
        self.drop.clear();
    }

    fn update_sizes(&mut self) {
        let rot = self.rotation;
        self.sizes = self.doc.as_ref().map(|d| d.pages.iter().map(|p| layout::rot_size(rot, p.w, p.h)).collect()).unwrap_or_default();
    }

    /// Show a document. `place` is where to start (None = first page).
    pub fn set_doc(&mut self, doc: Option<Doc>, place: Option<Place>) {
        let (path, pw) = doc.as_ref().map(|d| (Some(d.path.clone()), d.password.clone())).unwrap_or((None, None));
        self.generation = self.renderer.set_doc(path, pw);
        self.cancel_find();
        self.doc = doc.map(Rc::new);
        self.update_sizes();
        self.clear_tiles();
        self.page_gen.clear();
        self.sel = None;
        self.sel_rects.clear();
        self.find = Find::default();
        self.links.clear();
        self.marks.clear();
        self.picked = None;
        self.back.clear();
        self.forward.clear();
        self.undo.clear();
        self.redo.clear();
        self.cur_row = 0;
        self.last_click = None;
        self.hover_link = None;
        self.sx = 0.0;
        self.sy = 0.0;
        self.pending_place = place;
        self.relayout();
        self.apply_pending_place();
        self.emit(Change::Find);
    }

    /// Re-open after the file changed on disk, keeping the place.
    pub fn reload(&mut self, doc: Doc) {
        let place = self.place();
        let (zoom, fit) = (self.zoom, self.fit);
        let (needle, case) = (self.find.needle.clone(), self.find.case);
        self.set_doc(Some(doc), place);
        self.zoom = zoom;
        self.fit = fit;
        self.relayout();
        if let Some(p) = place {
            self.go_to_place(p, false);
        }
        if !needle.is_empty() {
            self.find(&needle, case);
        }
    }

    // ---------------------------------------------------------------- settings

    pub fn set_colors(&mut self, colors: Colors, night: Option<Recolor>) {
        self.colors = colors;
        if self.night != night {
            self.night = night;
            self.generation = self.renderer.set_recolor(night);
            self.clear_tiles();
        }
        self.dirty = true;
    }

    pub fn set_cache_limit(&mut self, mb: u32) {
        self.cache_limit = (mb.clamp(16, 1024) as usize) << 20;
    }

    pub fn rotation(&self) -> u32 {
        self.rotation
    }

    /// Rotate all pages by `delta` degrees (multiples of 90), keeping the current page.
    pub fn rotate(&mut self, delta: i32) {
        let page = self.current_page();
        self.rotation = ((self.rotation as i32 + delta).rem_euclid(360)) as u32;
        self.generation = self.renderer.set_rotation(self.rotation);
        self.update_sizes();
        self.clear_tiles();
        self.relayout();
        self.go_to_place(self.page_top(page), false);
    }

    /// Unrotated page rect -> displayed page rect.
    fn disp_rect(&self, page: usize, r: &Rect) -> Rect {
        match self.doc.as_ref().and_then(|d| d.pages.get(page)) {
            Some(p) => layout::rot_rect(self.rotation, p.w, p.h, r),
            None => *r,
        }
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    pub fn opts(&self) -> Opts {
        self.opts
    }

    fn ppp(&self) -> f64 {
        self.zoom * PX_PER_PT
    }

    pub fn set_fit(&mut self, fit: Fit) {
        let place = self.place();
        self.fit = fit;
        self.relayout();
        if let Some(p) = place {
            self.go_to_place(p, false);
        }
    }

    /// Set the zoom, keeping the document point under `anchor` (view coordinates) in place.
    pub fn set_zoom(&mut self, zoom: f64, anchor: Option<(f64, f64)>) {
        let zoom = zoom.clamp(layout::MIN_ZOOM, layout::MAX_ZOOM);
        let (ax, ay) = anchor.unwrap_or((self.vw / 2.0, self.vh / 2.0));
        let hit = self.doc_point(self.sx + ax, self.sy + ay, true);
        self.zoom = zoom;
        self.fit = Fit::None;
        self.relayout();
        if let Some(p) = hit {
            let (dx, dy) = self.disp_point(&p);
            if let Some(b) = self.page_box(p.page) {
                let ppp = self.ppp();
                self.scroll_to(b.x + dx * ppp - ax, b.y + dy * ppp - ay);
            }
        }
    }

    /// One step of a continuous zoom: tiles are only stretched until `zoom_settle`.
    pub fn zoom_live(&mut self, factor: f64, ax: f64, ay: f64) {
        if self.doc.is_none() {
            return;
        }
        self.zooming = true;
        self.set_zoom(self.zoom * factor, Some((ax, ay)));
    }

    pub fn zoom_settle(&mut self) {
        self.zooming = false;
        self.dirty = true;
    }

    pub fn zoom_step(&mut self, dir: i32) {
        const STEPS: &[f64] = &[0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0, 6.4, 8.0];
        let z = self.zoom;
        let next = match dir {
            1 => STEPS.iter().copied().find(|s| *s > z + 0.005).unwrap_or(layout::MAX_ZOOM),
            -1 => STEPS.iter().rev().copied().find(|s| *s < z - 0.005).unwrap_or(layout::MIN_ZOOM),
            _ => 1.0,
        };
        self.set_zoom(next, None);
    }

    pub fn set_opts(&mut self, opts: Opts) {
        let place = self.place();
        self.opts = opts;
        if let Some(p) = place {
            let rows = layout::rows(self.n_pages(), opts.dual, opts.cover);
            self.cur_row = rows.iter().position(|r| r.contains(&p.page)).unwrap_or(0);
        }
        self.relayout();
        if let Some(p) = place {
            self.go_to_place(p, false);
        }
    }

    // ---------------------------------------------------------------- layout

    fn relayout(&mut self) {
        self.dirty = true;
        if self.doc.is_none() {
            self.layout = layout::Layout::default();
            return;
        }
        if self.vw <= 0.0 {
            return;
        }
        if self.fit != Fit::None {
            self.zoom = layout::fit_zoom(&self.sizes, self.fit, self.opts.dual, self.vw, self.vh, self.zoom);
        }
        let n_rows = layout::rows(self.sizes.len(), self.opts.dual, self.opts.cover).len();
        self.cur_row = self.cur_row.min(n_rows.saturating_sub(1));
        self.layout = layout::compute(&self.sizes, self.zoom, self.opts, self.cur_row, self.vw, self.vh);
        self.scroll_to(self.sx, self.sy);
    }

    pub fn resize(&mut self, w: f64, h: f64, scale: f64) {
        if (self.vw, self.vh, self.scale) == (w, h, scale) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let place = if self.vw <= 0.0 { None } else { self.place() };
        let width_changed = self.vw != w;
        self.vw = w;
        self.vh = h;
        self.scale = scale.max(0.5);
        self.relayout();
        if let Some(p) = place
            && self.fit != Fit::None && (width_changed || self.fit == Fit::Page) {
                self.go_to_place(p, false);
            }
        self.apply_pending_place();
    }

    /// Show this place, now or as soon as the view has a size.
    pub fn start_at(&mut self, p: Place) {
        self.pending_place = Some(p);
        self.apply_pending_place();
    }

    fn apply_pending_place(&mut self) {
        if self.vw <= 0.0 || self.doc.is_none() {
            return;
        }
        if let Some(p) = self.pending_place.take() {
            self.go_to_place(p, false);
        }
    }

    /// Scroll position and its limits.
    pub fn scroll_info(&self) -> (f64, f64, f64, f64) {
        (self.sx, self.sy, (self.layout.w - self.vw).max(0.0), (self.layout.h - self.vh).max(0.0))
    }

    pub fn size(&self) -> (f64, f64) {
        (self.vw, self.vh)
    }

    pub fn scroll_to(&mut self, x: f64, y: f64) {
        let (_, _, mx, my) = self.scroll_info();
        let (x, y) = (x.clamp(0.0, mx), y.clamp(0.0, my));
        if (x, y) != (self.sx, self.sy) {
            self.sx = x;
            self.sy = y;
            self.dirty = true;
        }
    }

    fn page_box(&self, page: usize) -> Option<Bx> {
        self.layout.boxes.get(page).copied().flatten()
    }

    /// Pages whose boxes touch the strip y0..y1. Rows are in order, so the ends are found by
    /// binary search and a thousand-page book costs the same as a leaflet.
    fn pages_between(&self, y0: f64, y1: f64) -> std::ops::Range<usize> {
        if !self.opts.continuous {
            let row = self.layout.rows.get(self.cur_row);
            return row.map(|r| r[0]..r[r.len() - 1] + 1).unwrap_or(0..0);
        }
        let b = &self.layout.boxes;
        let mut lo = b.partition_point(|b| b.is_some_and(|b| b.y + b.h < y0));
        // The two pages of a spread may differ in height.
        lo = lo.saturating_sub(1);
        let hi = b.partition_point(|b| b.is_some_and(|b| b.y <= y1));
        lo..(hi + 1).min(b.len()).max(lo)
    }

    // ---------------------------------------------------------------- positions

    /// Page in the middle of the view (the one with the most visible area).
    pub fn current_page(&self) -> usize {
        let mut best = (0usize, -1.0f64);
        for i in self.pages_between(self.sy, self.sy + self.vh) {
            let Some(b) = self.page_box(i) else { continue };
            let h = (b.y + b.h).min(self.sy + self.vh) - b.y.max(self.sy);
            let w = (b.x + b.w).min(self.sx + self.vw) - b.x.max(self.sx);
            if h > 0.0 && w > 0.0 && h * w > best.1 + 1.0 {
                best = (i, h * w);
            }
        }
        best.0
    }

    pub fn n_pages(&self) -> usize {
        self.sizes.len()
    }

    /// The place at the top of the view.
    pub fn place(&self) -> Option<Place> {
        self.doc.as_ref()?;
        if self.vw <= 0.0 || self.pending_place.is_some() {
            return self.pending_place;
        }
        let ppp = self.ppp();
        // First page whose bottom is below the view top.
        for i in self.pages_between(self.sy, self.sy + self.vh) {
            let Some(b) = self.page_box(i) else { continue };
            if b.y + b.h > self.sy + 1.0 {
                return Some(Place { page: i, y: ((self.sy - b.y) / ppp).max(-MARGIN / ppp) });
            }
        }
        None
    }

    /// The point about a third down the view: what the reader is looking at.
    pub fn reading_point(&self) -> Option<DocPoint> {
        self.view_point(self.vw / 2.0, self.vh * 0.3, true)
    }

    /// Width / height of a typical page as shown.
    pub fn page_ratio(&self) -> f64 {
        let (w, h) = layout::typical_size(&self.sizes);
        if h > 0.0 { w / h } else { 0.75 }
    }

    fn page_top(&self, page: usize) -> Place {
        Place { page, y: -MARGIN / 2.0 / self.ppp() }
    }

    pub fn go_to_place(&mut self, p: Place, remember: bool) {
        let n = self.n_pages();
        if n == 0 {
            return;
        }
        if remember {
            self.push_history();
        }
        let page = p.page.min(n - 1);
        self.ensure_row(page);
        let Some(b) = self.page_box(page) else { return };
        // When zoomed wider than the window, keep the horizontal position if the target page
        // is already in view; otherwise center it.
        let centered = b.x + b.w / 2.0 - self.vw / 2.0;
        let x = if self.layout.w <= self.vw {
            0.0
        } else if (self.sx - centered).abs() < self.vw {
            self.sx
        } else {
            centered
        };
        self.scroll_to(x, b.y + p.y * self.ppp());
        self.jumped = true;
    }

    pub fn go_to_page(&mut self, page: usize) {
        self.go_to_place(self.page_top(page), true);
    }

    /// Single-page mode: make the row holding `page` the shown one.
    fn ensure_row(&mut self, page: usize) {
        if self.opts.continuous {
            return;
        }
        if let Some(&row) = self.layout.row_of.get(page)
            && row != self.cur_row {
                self.cur_row = row;
                self.relayout();
            }
    }

    fn push_history(&mut self) {
        if let Some(p) = self.place() {
            if self.back.last() != Some(&p) {
                self.back.push(p);
                if self.back.len() > 100 {
                    self.back.remove(0);
                }
            }
            self.forward.clear();
        }
    }

    pub fn history(&mut self, forward: bool) {
        let from = if forward { &mut self.forward } else { &mut self.back };
        let Some(p) = from.pop() else { return };
        if let Some(cur) = self.place() {
            if forward { self.back.push(cur) } else { self.forward.push(cur) }
        }
        self.go_to_place(p, false);
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn next_page(&mut self, dir: i32) {
        let n = self.n_pages() as i64;
        if n == 0 {
            return;
        }
        let cur = self.current_page();
        let target = if self.opts.dual {
            let rows = &self.layout.rows;
            let r = self.layout.row_of.get(cur).copied().unwrap_or(0) as i64 + dir as i64;
            rows.get(r.clamp(0, rows.len() as i64 - 1) as usize).and_then(|r| r.first().copied()).unwrap_or(cur)
        } else {
            (cur as i64 + dir as i64).clamp(0, n - 1) as usize
        };
        self.go_to_place(self.page_top(target), false);
    }

    /// Scroll by logical pixels. In single-page mode, pushing past the edge turns the page.
    /// Returns whether anything moved (a glide stops when it does not).
    pub fn scroll_by(&mut self, dx: f64, dy: f64) -> bool {
        if !self.opts.continuous && dy != 0.0 && dy.abs() > dx.abs() {
            let (_, y, _, my) = self.scroll_info();
            if (dy > 0.0 && y >= my - 0.5) || (dy < 0.0 && y <= 0.5) {
                if self.flip_block.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
                    return false;
                }
                self.flip_accum += dy / 60.0;
                if self.flip_accum.abs() >= 1.0 {
                    let dir = self.flip_accum.signum() as i32;
                    self.flip_accum = 0.0;
                    self.flip_block = Some(Instant::now());
                    self.flip_row(dir);
                    return false;
                }
                return true;
            }
            self.flip_accum = 0.0;
        }
        let before = (self.sx, self.sy);
        self.scroll_to(self.sx + dx, self.sy + dy);
        before != (self.sx, self.sy)
    }

    /// Keys in single-page mode turn the page at once when it is already at its edge.
    /// Returns true when they did.
    pub fn flip_at_edge(&mut self, dir: i32) -> bool {
        let (_, y, _, my) = self.scroll_info();
        if self.opts.continuous || !((dir > 0 && y >= my - 0.5) || (dir < 0 && y <= 0.5)) {
            return false;
        }
        self.flip_row(dir);
        true
    }

    fn flip_row(&mut self, dir: i32) {
        let next = self.cur_row as i64 + dir as i64;
        if next < 0 || next >= self.layout.rows.len() as i64 {
            return;
        }
        self.cur_row = next as usize;
        self.relayout();
        self.scroll_to(self.sx, if dir > 0 { 0.0 } else { f64::MAX });
    }

    pub fn page_label(&self, page: usize) -> String {
        self.doc.as_ref().and_then(|d| d.pages.get(page).map(|p| p.label.clone())).unwrap_or_default()
    }

    // ---------------------------------------------------------------- coordinates

    /// Document-space point (layout px) to a page point. With `nearest`, points between or
    /// beside pages snap to the closest page (used while selecting).
    fn doc_point(&self, x: f64, y: f64, nearest: bool) -> Option<DocPoint> {
        let ppp = self.ppp();
        let mut best: Option<(f64, usize, Bx)> = None;
        for i in self.pages_between(y - self.vh, y + self.vh) {
            let Some(b) = self.page_box(i) else { continue };
            if b.contains(x, y) {
                return Some(self.page_point(i, (x - b.x) / ppp, (y - b.y) / ppp));
            }
            if nearest {
                let dx = (b.x - x).max(x - b.x - b.w).max(0.0);
                let dy = (b.y - y).max(y - b.y - b.h).max(0.0);
                let d = dx * dx + dy * dy;
                if best.is_none_or(|bb| d < bb.0) {
                    best = Some((d, i, b));
                }
            }
        }
        best.map(|(_, i, b)| self.page_point(i, ((x - b.x) / ppp).clamp(0.0, b.w / ppp), ((y - b.y) / ppp).clamp(0.0, b.h / ppp)))
    }

    /// Displayed page point -> unrotated page point.
    fn page_point(&self, page: usize, dx: f64, dy: f64) -> DocPoint {
        let (x, y) = match self.doc.as_ref().and_then(|d| d.pages.get(page)) {
            Some(p) => layout::unrot_point(self.rotation, p.w, p.h, dx, dy),
            None => (dx, dy),
        };
        DocPoint { page, x, y }
    }

    /// Unrotated page point -> displayed page point.
    fn disp_point(&self, p: &DocPoint) -> (f64, f64) {
        match self.doc.as_ref().and_then(|d| d.pages.get(p.page)) {
            Some(pg) => layout::rot_point(self.rotation, pg.w, pg.h, p.x, p.y),
            None => (p.x, p.y),
        }
    }

    fn view_point(&self, x: f64, y: f64, nearest: bool) -> Option<DocPoint> {
        self.doc_point(x + self.sx, y + self.sy, nearest)
    }

    /// A page rectangle in view coordinates.
    fn view_rect(&self, page: usize, r: &Rect) -> Option<Rect> {
        let b = self.page_box(page)?;
        let r = self.disp_rect(page, r);
        let ppp = self.ppp();
        let (ox, oy) = (b.x - self.sx, b.y - self.sy);
        Some(Rect::new(ox + r.x0 * ppp, oy + r.y0 * ppp, ox + r.x1 * ppp, oy + r.y1 * ppp))
    }

    /// Scroll so a page rectangle is visible, centering it if it is not.
    fn reveal(&mut self, page: usize, r: &Rect) {
        self.ensure_row(page);
        let Some(r) = self.view_rect(page, r) else { return };
        let nx = if r.x0 < 0.0 || r.x1 > self.vw { self.sx + (r.x0 + r.x1 - self.vw) / 2.0 } else { self.sx };
        // The find bar floats over the top of the view.
        let ny = if r.y0 < 64.0 || r.y1 > self.vh - 8.0 { self.sy + (r.y0 + r.y1) / 2.0 - self.vh / 3.0 } else { self.sy };
        self.scroll_to(nx, ny);
    }

    // ---------------------------------------------------------------- drawing

    /// What to draw now, in view coordinates; also asks the render thread for missing tiles.
    pub fn frame(&mut self) -> Frame {
        let mut out = Frame { add: std::mem::take(&mut self.add), ..Frame::default() };
        self.frame += 1;
        self.dirty = false;
        if self.doc.is_some() && self.vw > 0.0 {
            self.compose(&mut out);
        }
        out.drop = std::mem::take(&mut self.drop);
        out
    }

    fn compose(&mut self, out: &mut Frame) {
        let (s, sx, sy, vw, vh) = (self.scale, self.sx, self.sy, self.vw, self.vh);
        let frame = self.frame;
        let ppp = self.ppp();
        let rq = render::quantize(ppp * s);
        let rs = rq as f64 / 1000.0;
        let tile = TILE as f64;
        let page_bg = argb(255, self.night.map(|n| n.bg).unwrap_or([255; 3]));
        let snap = |v: f64| (v * s).round() / s;
        // Draw ahead by up to 3/4 of a screen, but only what fits the cache next to the screen:
        // tiles that are wanted are never dropped, so asking for too many would never settle.
        let screen = (vw * s * vh * s * 4.0).max(1.0);
        let margin = vh * ((self.cache_limit as f64 * 0.7 / screen - 1.0) / 2.0).clamp(0.0, 0.75);
        let fill = |x: f64, y: f64, w: f64, h: f64, color: u32| Fill { x: x as f32, y: y as f32, w: w as f32, h: h as f32, color };
        let (mut jobs, mut prefetch, mut previews) = (Vec::new(), Vec::new(), Vec::new());
        for i in self.pages_between(sy - margin, sy + vh + margin) {
            let Some(b) = self.page_box(i) else { continue };
            if b.y + b.h < sy - margin || b.y > sy + vh + margin || b.x + b.w < sx || b.x > sx + vw {
                continue;
            }
            let visible = b.y + b.h >= sy && b.y <= sy + vh;
            let page = i as u32;
            let min_gen = self.page_gen.get(&page).copied().unwrap_or(0);
            // Is this tile there (and wanted: that keeps it in the cache)?
            let mut have = |k: TileKey| match self.tiles.get_mut(&k) {
                Some(t) => {
                    t.used = frame;
                    t.generation >= min_gen
                }
                None => false,
            };
            let pkey = TileKey { page, scale: 0, tx: 0, ty: 0 };
            if !have(pkey) {
                previews.push(Job { page, scale: 0, tiles: vec![(0, 0)] });
            }
            // Visible part of the page, in page device pixels.
            let y_lo = if visible { sy } else { sy - margin };
            let y_hi = if visible { sy + vh } else { sy + vh + margin };
            let full_w = (self.sizes[i].0 * rs).ceil();
            let full_h = (self.sizes[i].1 * rs).ceil();
            let dev = |v: f64, o: f64| ((v - o) / ppp * rs).max(0.0);
            let last = |v: f64, full: f64| ((v.min(full) - 1.0).max(0.0) / tile).floor() as u32;
            let tx0 = (dev(sx.max(b.x), b.x) / tile).floor() as u32;
            let tx1 = last(dev((sx + vw).min(b.x + b.w), b.x), full_w);
            let ty0 = (dev(y_lo.max(b.y), b.y) / tile).floor() as u32;
            let ty1 = last(dev(y_hi.min(b.y + b.h), b.y), full_h);
            let mut want = Vec::new();
            let mut have_all = true;
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    if !have(TileKey { page, scale: rq, tx, ty }) {
                        want.push((tx, ty));
                        have_all = false;
                    }
                }
            }
            if !self.zooming && !want.is_empty() {
                let job = Job { page, scale: rq, tiles: want };
                if visible { jobs.push(job) } else { prefetch.push(job) }
            }
            if visible && !self.zooming {
                // The rows just outside the view, so scrolling finds them ready.
                let y0 = (dev((sy - margin).max(b.y), b.y) / tile).floor() as u32;
                let y1 = last(dev((sy + vh + margin).min(b.y + b.h), b.y), full_h);
                let mut later = Vec::new();
                for ty in (y0..ty0).chain(ty1 + 1..=y1) {
                    for tx in tx0..=tx1 {
                        if !have(TileKey { page, scale: rq, tx, ty }) {
                            later.push((tx, ty));
                        }
                    }
                }
                if !later.is_empty() {
                    prefetch.push(Job { page, scale: rq, tiles: later });
                }
            }
            if !visible {
                continue;
            }

            // ---- the page: edge, then tiles; paper and preview only while tiles are missing
            let (x, y) = (snap(b.x - sx), snap(b.y - sy));
            let px = 1.0 / s;
            out.under.push(fill(x - px, y - px, b.w + 2.0 * px, b.h + 2.0 * px, argb(255, self.colors.page_edge)));
            let mut draws: Vec<(TileKey, Quad)> = Vec::new();
            let quad = |k: &TileKey, t: &Tile, unit: f64, linear: bool| Quad {
                id: t.id,
                x: (x + (k.tx * TILE) as f64 * unit) as f32,
                y: (y + (k.ty * TILE) as f64 * unit) as f32,
                w: (t.w as f64 * unit) as f32,
                h: (t.h as f64 * unit) as f32,
                linear,
            };
            if !have_all {
                out.under.push(fill(x, y, b.w, b.h, page_bg));
                if let Some(t) = self.tiles.get(&pkey) {
                    draws.push((pkey, Quad { id: t.id, x: x as f32, y: y as f32, w: b.w as f32, h: b.h as f32, linear: true }));
                }
                // Tiles of the closest other zoom level.
                let near = self.tiles.keys().filter(|k| k.page == page && k.scale != 0 && k.scale != rq).map(|k| k.scale).min_by_key(|sc| sc.abs_diff(rq));
                if let Some(other) = near {
                    let unit = ppp * 1000.0 / other as f64;
                    draws.extend(self.tiles.iter().filter(|(k, _)| k.page == page && k.scale == other).map(|(k, t)| (*k, quad(k, t, unit, true))));
                }
            }
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let k = TileKey { page, scale: rq, tx, ty };
                    if let Some(t) = self.tiles.get(&k) {
                        draws.push((k, quad(&k, t, 1.0 / s, false)));
                    }
                }
            }
            for (k, q) in draws {
                if let Some(t) = self.tiles.get_mut(&k) {
                    t.used = frame;
                }
                out.quads.push(q);
            }

            // ---- overlays: search matches, then the selection
            let area = |r: &Rect| {
                let r = self.disp_rect(i, r);
                (x + r.x0 * ppp, y + r.y0 * ppp, (r.w() * ppp).max(1.0), (r.h() * ppp).max(1.0))
            };
            for (mi, m) in self.find.per_page.get(i).into_iter().flatten().enumerate() {
                let (mx, my, mw, mh) = area(m);
                let (mx, my, mw, mh) = (mx - 1.5, my - 1.0, mw + 3.0, mh + 2.0);
                if self.find.current == Some((i, mi)) {
                    let c = argb(255, self.colors.accent);
                    out.over.push(fill(mx, my, mw, mh, argb(110, self.colors.accent)));
                    for (ex, ey, ew, eh) in [(mx, my, mw, 1.5), (mx, my + mh - 1.5, mw, 1.5), (mx, my, 1.5, mh), (mx + mw - 1.5, my, 1.5, mh)] {
                        out.over.push(fill(ex, ey, ew, eh, c));
                    }
                } else {
                    out.over.push(fill(mx, my, mw, mh, argb(100, self.colors.find)));
                }
            }
            for (_, rects) in self.sel_rects.iter().filter(|(p, _)| *p == i) {
                for r in rects {
                    let (rx, ry, rw, rh) = area(r);
                    out.over.push(fill(rx, ry, rw, rh, argb(80, self.colors.accent)));
                }
            }
        }
        // Previews first: they are cheap and fill a page at once. Then what is on screen,
        // then what is about to be.
        previews.append(&mut jobs);
        previews.append(&mut prefetch);
        if self.last_jobs != previews {
            self.last_jobs.clone_from(&previews);
            self.renderer.request(previews);
        }
    }

    pub fn on_rendered(&mut self, r: Rendered) {
        if r.generation != self.generation {
            return;
        }
        let bytes = r.data.len();
        let id = self.next_id;
        self.next_id += 1;
        let t = Tile { id, w: r.w, h: r.h, bytes, used: self.frame, generation: self.generation };
        if let Some(old) = self.tiles.insert(r.key, t) {
            self.tile_bytes -= old.bytes;
            self.forget_texture(old.id);
        }
        self.tile_bytes += bytes;
        self.add.push(TileData { id, w: r.w, h: r.h, data: r.data });
        // Drop the job from the remembered list so a re-request is not suppressed.
        self.last_jobs.clear();
        if self.tile_bytes > self.cache_limit {
            let mut entries: Vec<(TileKey, u64)> = self.tiles.iter().map(|(k, t)| (*k, t.used)).collect();
            entries.sort_by_key(|e| e.1);
            for (k, used) in entries {
                if self.tile_bytes <= self.cache_limit * 3 / 4 || used >= self.frame {
                    break;
                }
                if let Some(t) = self.tiles.remove(&k) {
                    self.tile_bytes -= t.bytes;
                    self.forget_texture(t.id);
                }
            }
        }
        self.dirty = true;
    }

    fn forget_texture(&mut self, id: u64) {
        // Not uploaded yet: just drop the bytes.
        let n = self.add.len();
        self.add.retain(|a| a.id != id);
        if self.add.len() == n {
            self.drop.push(id);
        }
    }

    // ---------------------------------------------------------------- pointer

    fn links_on(&mut self, page: usize) -> Rc<Vec<pdf::Link>> {
        let doc = self.doc.clone();
        self.links.entry(page).or_insert_with(|| Rc::new(doc.map(|d| d.links(page)).unwrap_or_default())).clone()
    }

    fn link_at(&mut self, p: &DocPoint) -> Option<Target> {
        self.links_on(p.page).iter().find(|l| l.rect.contains(p.x, p.y)).map(|l| l.target.clone())
    }

    fn marks_on(&mut self, page: usize) -> PageMarks {
        let doc = self.doc.clone();
        self.marks.entry(page).or_insert_with(|| Rc::new(doc.map(|d| d.marks(page)).unwrap_or_default())).clone()
    }

    fn mark_at(&mut self, p: &DocPoint) -> Option<usize> {
        self.marks_on(p.page).iter().position(|(b, q, _)| if q.is_empty() { b.contains(p.x, p.y) } else { q.iter().any(|r| r.contains(p.x, p.y)) })
    }

    /// Pointer moved without a button: returns the cursor to show.
    pub fn hover(&mut self, x: f64, y: f64) -> i32 {
        let p = self.view_point(x, y, false);
        let link = p.as_ref().and_then(|p| self.link_at(p));
        let cursor = if link.is_some() { cursor::HAND } else if p.is_some() { cursor::TEXT } else { cursor::ARROW };
        self.hover_link = link.map(|t| match t {
            Target::Uri(u) => u,
            Target::File(f) => f,
            Target::Page { page, .. } => format!("Go to page {}", self.page_label(page)),
        });
        cursor
    }

    pub fn leave(&mut self) {
        self.hover_link = None;
    }

    pub fn hover_link(&self) -> Option<&str> {
        self.hover_link.as_deref()
    }

    /// Primary button down. `n` is the click count.
    pub fn press(&mut self, n: i32, x: f64, y: f64, shift: bool) {
        self.picked = None;
        self.dirty = true;
        let on_link = self.view_point(x, y, false).and_then(|p| self.link_at(&p));
        self.drag = Drag { active: true, start: (x, y), last: (x, y), on_link: if n == 1 { on_link } else { None }, ..Drag::default() };
        let Some(p) = self.view_point(x, y, true) else {
            self.clear_selection();
            return;
        };
        self.last_click = Some(p);
        match n {
            1 if shift && self.sel.is_some() => {
                self.extend_selection_to(x, y);
                self.selection_done();
            }
            1 => {
                self.drag.style = Some(SelStyle::Glyph);
                self.clear_selection();
                self.sel = Some(Selection { start: p, end: p, style: SelStyle::Glyph });
            }
            _ => {
                let style = if n == 2 { SelStyle::Word } else { SelStyle::Line };
                self.drag.style = Some(style);
                self.sel = Some(Selection { start: p, end: p, style });
                self.update_sel_rects();
                self.selection_done();
            }
        }
    }

    pub fn pan_start(&mut self) {
        self.drag = Drag { active: true, pan: Some((self.sx, self.sy)), ..Drag::default() };
    }

    /// Pointer moved with a button down (`x0`, `y0`: where it went down, for panning).
    pub fn drag_to(&mut self, x: f64, y: f64, x0: f64, y0: f64) {
        if let Some((px, py)) = self.drag.pan {
            self.scroll_to(px - (x - x0), py - (y - y0));
            return;
        }
        if !self.drag.active {
            return;
        }
        self.drag.last = (x, y);
        let (sx, sy) = self.drag.start;
        if !self.drag.moved && (x - sx).hypot(y - sy) < 4.0 {
            return;
        }
        self.drag.moved = true;
        self.extend_selection_to(x, y);
    }

    pub fn release(&mut self) {
        let d = std::mem::take(&mut self.drag);
        if !d.active || d.pan.is_some() {
            return;
        }
        if d.moved {
            self.selection_done();
        } else if let Some(t) = d.on_link {
            self.follow(t);
        } else if self.sel_rects.is_empty()
            && let Some(p) = self.view_point(d.start.0, d.start.1, false) {
                self.picked = self.mark_at(&p).map(|i| (p.page, i));
            }
    }

    /// While selecting past the view's edge, scroll toward the pointer. Called once per frame
    /// (`dt` seconds) as long as it returns true.
    pub fn autoscroll(&mut self, dt: f64) -> bool {
        if !self.drag.active || !self.drag.moved || self.drag.pan.is_some() {
            return false;
        }
        let (x, y) = self.drag.last;
        let over = |v: f64, max: f64| if v < 0.0 { v } else if v > max { v - max } else { 0.0 };
        let speed = |d: f64| (d * 20.0).clamp(-3000.0, 3000.0) * dt;
        let (dx, dy) = (speed(over(x, self.vw)), speed(over(y, self.vh)));
        if dx == 0.0 && dy == 0.0 {
            return false;
        }
        self.scroll_to(self.sx + dx, self.sy + dy);
        self.extend_selection_to(x, y);
        true
    }

    // ---------------------------------------------------------------- selection

    fn extend_selection_to(&mut self, x: f64, y: f64) {
        let Some(p) = self.view_point(x, y, true) else { return };
        let style = self.drag.style.unwrap_or(SelStyle::Glyph);
        match &mut self.sel {
            Some(s) => {
                s.end = p;
                s.style = style;
            }
            None => self.sel = Some(Selection { start: p, end: p, style }),
        }
        self.update_sel_rects();
    }

    /// Pages and point pairs covered by the selection, in reading order.
    fn sel_spans(&self) -> Vec<(usize, (f64, f64), (f64, f64))> {
        let (Some(sel), Some(doc)) = (self.sel, self.doc.as_ref()) else { return Vec::new() };
        let (a, b) = if (sel.start.page, sel.start.y, sel.start.x) <= (sel.end.page, sel.end.y, sel.end.x) {
            (sel.start, sel.end)
        } else {
            (sel.end, sel.start)
        };
        (a.page..=b.page)
            .map(|page| {
                let from = if page == a.page { (a.x, a.y) } else { (0.0, 0.0) };
                let to = if page == b.page { (b.x, b.y) } else { (doc.pages[page].w, doc.pages[page].h) };
                (page, from, to)
            })
            .collect()
    }

    fn update_sel_rects(&mut self) {
        self.sel_rects.clear();
        self.dirty = true;
        let (Some(doc), Some(sel)) = (self.doc.clone(), self.sel) else { return };
        if sel.start == sel.end && sel.style == SelStyle::Glyph {
            return;
        }
        for (page, a, b) in self.sel_spans() {
            let rects = doc.selection_rects(page, a, b, sel.style);
            if !rects.is_empty() {
                self.sel_rects.push((page, rects));
            }
        }
    }

    fn selection_done(&mut self) {
        let text = self.selected_text();
        if !text.is_empty() {
            self.emit(Change::Selected(text));
        }
    }

    pub fn has_selection(&self) -> bool {
        !self.sel_rects.is_empty()
    }

    /// Bounding box in view coordinates of the selection's visible part, or of the clicked
    /// highlight, for the little toolbar next to it.
    pub fn popup_anchor(&self) -> Option<Rect> {
        if self.drag.active {
            return None;
        }
        let mut boxes: Vec<Rect> = Vec::new();
        if let Some((page, i)) = self.picked {
            let (b, _, _) = self.marks.get(&page)?.get(i)?;
            boxes.extend(self.view_rect(page, b));
        }
        for (page, rects) in &self.sel_rects {
            boxes.extend(rects.iter().filter_map(|r| self.view_rect(*page, r)));
        }
        boxes
            .into_iter()
            .filter(|r| r.y1 > 0.0 && r.y0 < self.vh)
            .reduce(|a, b| Rect::new(a.x0.min(b.x0), a.y0.min(b.y0), a.x1.max(b.x1), a.y1.max(b.y1)))
    }

    /// The clicked highlight's color.
    pub fn picked_color(&self) -> Option<Color> {
        let (page, i) = self.picked?;
        Some(self.marks.get(&page)?.get(i)?.2)
    }

    pub fn clear_selection(&mut self) -> bool {
        let had = self.has_selection() || self.picked.is_some();
        self.sel = None;
        self.sel_rects.clear();
        self.picked = None;
        self.dirty |= had;
        had
    }

    pub fn selected_text(&self) -> String {
        let (Some(doc), Some(sel)) = (&self.doc, self.sel) else { return String::new() };
        if !self.has_selection() {
            return String::new();
        }
        let parts: Vec<String> = self.sel_spans().into_iter().map(|(p, a, b)| doc.selected_text(p, a, b, sel.style)).collect();
        parts.join("\n").trim_end().to_string()
    }

    pub fn select_page(&mut self) {
        let Some(doc) = self.doc.clone() else { return };
        let page = self.current_page();
        self.sel = Some(Selection {
            start: DocPoint { page, x: 0.0, y: 0.0 },
            end: DocPoint { page, x: doc.pages[page].w, y: doc.pages[page].h },
            style: SelStyle::Glyph,
        });
        self.update_sel_rects();
        self.selection_done();
    }

    pub fn follow(&mut self, t: Target) {
        match t {
            Target::Page { page, x, y } => {
                let ppp = self.ppp();
                let y = match y {
                    Some(y) => self.disp_point(&DocPoint { page, x: x.unwrap_or(0.0), y }).1 - 12.0 / ppp,
                    None => -MARGIN / 2.0 / ppp,
                };
                self.go_to_place(Place { page, y }, true);
            }
            Target::Uri(u) => self.emit(Change::OpenUri(u)),
            Target::File(f) => self.emit(Change::OpenFile(f)),
        }
    }

    // ---------------------------------------------------------------- search

    fn cancel_find(&self) {
        self.find_gen.fetch_add(1, Ordering::SeqCst);
    }

    /// Search the whole document on a worker thread, starting at the current page.
    pub fn find(&mut self, needle: &str, case: bool) {
        self.cancel_find();
        self.dirty = true;
        let generation = self.find_gen.load(Ordering::SeqCst);
        let Some(doc) = self.doc.clone() else { return };
        let n = doc.n_pages();
        let start = self.current_page();
        self.find = Find { needle: needle.to_string(), case, per_page: vec![Vec::new(); n], start_page: start, running: !needle.is_empty(), ..Find::default() };
        self.emit(Change::Find);
        if needle.is_empty() {
            return;
        }
        let (path, password, needle) = (doc.path.clone(), doc.password.clone(), needle.to_string());
        let (flag, tx) = (self.find_gen.clone(), self.tx.clone());
        std::thread::Builder::new()
            .name("find".into())
            .spawn(move || {
                let Ok(d) = pdf::open_raw(&path, password.as_deref()) else { return };
                let mut quiet = 0;
                for k in 0..n {
                    if flag.load(Ordering::SeqCst) != generation {
                        return;
                    }
                    let page = (start + k) % n;
                    let rects = pdf::find_on_page(&d, page, &needle, case);
                    // Pages without a match only matter as progress: wake the app for some.
                    quiet = if rects.is_empty() { quiet + 1 } else { 0 };
                    let m = Msg::Found { generation, page, rects };
                    let ok = if quiet % 32 == 0 || k + 1 == n { render::send(&tx, m) } else { tx.send(m).is_ok() };
                    if !ok {
                        return;
                    }
                }
            })
            .ok();
    }

    pub fn on_found(&mut self, generation: u64, page: usize, rects: Vec<Rect>) {
        if self.find_gen.load(Ordering::SeqCst) != generation || page >= self.find.per_page.len() {
            return;
        }
        self.find.searched += 1;
        self.find.total += rects.len();
        if self.find.searched >= self.find.per_page.len() {
            self.find.running = false;
        }
        let first = self.find.current.is_none() && !rects.is_empty();
        self.find.per_page[page] = rects;
        if first {
            self.find.current = Some((page, 0));
            self.reveal_current_match();
        }
        self.dirty = true;
        if self.changes.last() != Some(&Change::Find) {
            self.emit(Change::Find);
        }
    }

    pub fn find_step(&mut self, dir: i32) {
        let n = self.find.per_page.len();
        if n == 0 || self.find.total == 0 {
            return;
        }
        let (mut page, mut idx) = match self.find.current {
            Some((p, i)) => (p, Some(i as i64)),
            None => (self.find.start_page, None),
        };
        for _ in 0..=n {
            let len = self.find.per_page[page].len() as i64;
            let cand = match idx {
                Some(i) => i + dir as i64,
                None => if dir > 0 { 0 } else { len - 1 },
            };
            if cand >= 0 && cand < len {
                self.find.current = Some((page, cand as usize));
                self.reveal_current_match();
                self.dirty = true;
                self.emit(Change::Find);
                return;
            }
            page = if dir > 0 { (page + 1) % n } else { (page + n - 1) % n };
            idx = None;
        }
    }

    fn reveal_current_match(&mut self) {
        if let Some((p, i)) = self.find.current
            && let Some(r) = self.find.per_page.get(p).and_then(|v| v.get(i)).copied() {
                self.reveal(p, &r);
            }
    }

    pub fn clear_find(&mut self) {
        self.cancel_find();
        self.find = Find::default();
        self.dirty = true;
        self.emit(Change::Find);
    }

    /// (current match number, total, still searching)
    pub fn find_status(&self) -> (Option<usize>, usize, bool) {
        let f = &self.find;
        let cur = f.current.map(|(p, i)| f.per_page[..p].iter().map(|v| v.len()).sum::<usize>() + i + 1);
        (cur, f.total, f.running)
    }

    // ---------------------------------------------------------------- highlights

    pub fn own_save(&self) -> Option<(std::time::SystemTime, u64)> {
        self.own_save
    }

    pub fn set_highlight_color(&mut self, rgb: Color) {
        self.highlight = rgb;
    }

    /// Highlight the selection, or the current search match when nothing is selected (so
    /// highlighting works from the keyboard: find, then highlight). With a highlight picked,
    /// give that one the color. False when there is nothing to highlight.
    pub fn highlight(&mut self, color: Option<Color>) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let color = color.unwrap_or(self.highlight);
        let mut edits = Vec::new();
        let mut spans = self.sel_rects.clone();
        if let Some((page, i)) = self.picked {
            let Some((bound, quads, old)) = self.marks_on(page).get(i).cloned() else { return false };
            let rects = if quads.is_empty() { vec![bound] } else { quads };
            edits.push(Edit::Removed { page, items: vec![(rects.clone(), old)] });
            edits.push(Edit::Added { page, rects, color });
        } else {
            if spans.is_empty()
                && let Some((p, i)) = self.find.current
                && let Some(r) = self.find.per_page.get(p).and_then(|v| v.get(i)) {
                    // Search boxes hug the glyphs; widen a little to cover the line like a selection.
                    spans.push((p, vec![Rect::new(r.x0 - 0.5, r.y0 - 1.0, r.x1 + 0.5, r.y1 + 1.0)]));
                }
            edits.extend(spans.into_iter().map(|(page, rects)| Edit::Added { page, rects, color }));
        }
        if edits.is_empty() {
            return false;
        }
        self.clear_selection();
        self.commit(&doc, edits);
        true
    }

    /// Remove highlights under the selection, or the clicked one.
    pub fn remove_highlight(&mut self) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let mut areas: Vec<(usize, Rect)> = self.sel_rects.iter().flat_map(|(p, rects)| rects.iter().map(|r| (*p, *r))).collect();
        if areas.is_empty()
            && let Some(c) = self.last_click {
                areas.push((c.page, Rect::new(c.x - 0.5, c.y - 0.5, c.x + 0.5, c.y + 0.5)));
            }
        let mut edits: Vec<Edit> = Vec::new();
        for (page, area) in areas {
            let items = doc.remove_highlights(page, area);
            if !items.is_empty() {
                edits.push(Edit::Removed { page, items });
            }
        }
        if edits.is_empty() {
            return false;
        }
        self.clear_selection();
        self.redo.clear();
        let pages = edit_pages(&edits);
        self.undo.push(edits);
        self.annotations_changed(&pages);
        true
    }

    fn commit(&mut self, doc: &Doc, edits: Vec<Edit>) {
        for e in &edits {
            apply_edit(doc, e, false);
        }
        self.redo.clear();
        let pages = edit_pages(&edits);
        self.undo.push(edits);
        self.annotations_changed(&pages);
    }

    pub fn undo(&mut self, redo: bool) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let Some(edits) = (if redo { self.redo.pop() } else { self.undo.pop() }) else { return false };
        if redo {
            edits.iter().for_each(|e| apply_edit(&doc, e, false));
        } else {
            edits.iter().rev().for_each(|e| apply_edit(&doc, e, true));
        }
        let pages = edit_pages(&edits);
        if redo { self.undo.push(edits) } else { self.redo.push(edits) }
        self.picked = None;
        self.annotations_changed(&pages);
        true
    }

    /// Links on the visible pages: (link, the text under it).
    pub fn visible_links(&mut self) -> Vec<(pdf::Link, String)> {
        let Some(doc) = self.doc.clone() else { return Vec::new() };
        let mut out = Vec::new();
        for page in self.pages_between(self.sy, self.sy + self.vh) {
            if !self.page_box(page).is_some_and(|b| b.y + b.h >= self.sy && b.y <= self.sy + self.vh) {
                continue;
            }
            for l in self.links_on(page).iter() {
                let mid = (l.rect.y0 + l.rect.y1) / 2.0;
                let text = doc.selected_text(page, (l.rect.x0, mid), (l.rect.x1, mid), SelStyle::Glyph);
                out.push((l.clone(), pdf::one_line(&text)));
            }
        }
        out
    }

    pub fn reveal_rect(&mut self, page: usize, r: Rect) {
        self.push_history();
        self.reveal(page, &r);
    }

    /// Save the document and re-render the touched pages.
    fn annotations_changed(&mut self, pages: &[usize]) {
        let Some(doc) = self.doc.clone() else { return };
        match doc.save_atomic() {
            Ok(()) => {
                let meta = std::fs::metadata(&doc.path).ok();
                self.own_save = meta.and_then(|m| Some((m.modified().ok()?, m.len())));
            }
            Err(e) => self.emit(Change::Message(format!("Could not save highlights: {e}"))),
        }
        // The worker re-opens the saved file; keep showing old tiles until new ones arrive.
        let old = self.generation;
        self.generation = self.renderer.set_doc(Some(doc.path.clone()), doc.password.clone());
        for (k, t) in self.tiles.iter_mut() {
            if pages.contains(&(k.page as usize)) {
                t.generation = self.generation - 1;
            } else if t.generation == old {
                t.generation = self.generation;
            }
        }
        for p in pages {
            self.page_gen.insert(*p as u32, self.generation);
            self.marks.remove(p);
        }
        self.last_jobs.clear();
        self.dirty = true;
        self.emit(Change::Annotations);
    }
}

fn edit_pages(edits: &[Edit]) -> Vec<usize> {
    let mut v: Vec<usize> = edits.iter().map(|e| match e { Edit::Added { page, .. } | Edit::Removed { page, .. } => *page }).collect();
    v.sort();
    v.dedup();
    v
}

/// Do an edit in the document, or undo it.
fn apply_edit(doc: &Doc, e: &Edit, reverse: bool) {
    let inner = |r: &Rect| Rect::new(r.x0 + 0.5, r.y0 + 0.5, r.x1 - 0.5, r.y1 - 0.5);
    match (e, reverse) {
        (Edit::Added { page, rects, color }, false) => {
            doc.add_highlight(*page, rects, *color);
        }
        (Edit::Added { page, rects, .. }, true) => {
            for r in rects {
                doc.remove_highlights(*page, inner(r));
            }
        }
        (Edit::Removed { page, items }, false) => {
            for r in items.iter().flat_map(|(rects, _)| rects) {
                doc.remove_highlights(*page, inner(r));
            }
        }
        (Edit::Removed { page, items }, true) => {
            for (rects, color) in items {
                doc.add_highlight(*page, rects, *color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> (View, std::sync::mpsc::Receiver<Msg>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut v = View::new(tx);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.pdf");
        v.resize(1000.0, 700.0, 2.0);
        v.set_doc(Some(Doc::open(&path, None).unwrap()), None);
        (v, rx)
    }

    /// Draw, wait for the render thread, and draw again until nothing is missing.
    fn settle(v: &mut View, rx: &std::sync::mpsc::Receiver<Msg>) -> Frame {
        v.frame();
        let mut n = 0;
        while let Ok(m) = rx.recv_timeout(Duration::from_millis(300)) {
            n += 1;
            assert!(n < 300, "tiles are requested over and over");
            if let Msg::Tile(t) = m {
                v.on_rendered(t);
            }
            v.frame();
        }
        v.frame()
    }

    #[test]
    fn a_settled_frame_is_only_sharp_tiles() {
        let (mut v, rx) = view();
        let f = settle(&mut v, &rx);
        assert!(!f.quads.is_empty() && f.quads.iter().all(|q| !q.linear));
        // Tiles cover the page area on screen.
        let area: f32 = f.quads.iter().map(|q| (q.w * (q.y + q.h).min(700.0) - q.w * q.y.max(0.0)).max(0.0)).sum();
        assert!(area > 0.8 * 1000.0 * 600.0, "{area}");
    }

    #[test]
    fn zooming_live_asks_for_nothing_until_it_settles() {
        let (mut v, rx) = view();
        settle(&mut v, &rx);
        v.zoom_live(1.3, 500.0, 300.0);
        let f = v.frame();
        assert!(f.quads.iter().any(|q| q.linear));
        assert!(v.last_jobs.iter().all(|j| j.scale == 0));
        v.zoom_settle();
        let f = settle(&mut v, &rx);
        assert!(f.quads.iter().all(|q| !q.linear));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let (mut v, _rx) = view();
        v.scroll_to(0.0, 1500.0);
        let a = v.view_point(400.0, 300.0, true).unwrap();
        v.set_zoom(v.zoom() * 1.7, Some((400.0, 300.0)));
        let b = v.view_point(400.0, 300.0, true).unwrap();
        assert!(a.page == b.page && (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0, "{a:?} {b:?}");
    }

    #[test]
    fn places_survive_a_round_trip() {
        let (mut v, _rx) = view();
        v.go_to_page(5);
        assert_eq!(v.current_page(), 5);
        let p = v.place().unwrap();
        v.history(false);
        assert_eq!(v.current_page(), 0);
        v.history(true);
        assert_eq!(v.place().unwrap().page, p.page);
    }

    #[test]
    fn the_cache_stays_under_its_limit() {
        let (mut v, rx) = view();
        v.set_cache_limit(16);
        for page in 0..10 {
            v.go_to_page(page);
            settle(&mut v, &rx);
        }
        // The current screen and its surroundings are never evicted, so allow them on top.
        assert!(v.tile_bytes < 40 << 20, "{}", v.tile_bytes);
        assert!(v.tiles.len() < 80);
    }
}
