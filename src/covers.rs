//! First pages of recent files, for the start screen. Drawn once by a short-lived thread and
//! kept as small PNGs in ~/.cache/docview/covers.

use crate::render::{self, Msg, Thumb};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

fn dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("docview/covers"))
}

/// Cache file for a document as it is now: a changed file gets a new cover.
fn cache_file(path: &Path, width: i32) -> Option<PathBuf> {
    let m = std::fs::metadata(path).ok()?;
    let mut h = DefaultHasher::new();
    (path, m.len(), m.modified().ok()?, width).hash(&mut h);
    Some(dir()?.join(format!("{:016x}.png", h.finish())))
}

fn load(file: &Path) -> Option<(i32, i32, Vec<u8>)> {
    let mut s = cairo::ImageSurface::create_from_png(&mut std::fs::File::open(file).ok()?).ok()?;
    let (w, h, stride) = (s.width(), s.height(), s.stride() as usize);
    let data = s.data().ok()?;
    Some((w, h, data.chunks(stride).flat_map(|r| &r[..w as usize * 4]).copied().collect()))
}

fn store(file: &Path, w: i32, h: i32, data: &[u8]) -> Option<()> {
    let s = cairo::ImageSurface::create_for_data(data.to_vec(), cairo::Format::Rgb24, w, h, w * 4).ok()?;
    let mut png = Vec::new();
    s.write_to_png(&mut png).ok()?;
    crate::state::atomic_write(file, &png).ok()
}

fn cover(path: &Path, width: i32) -> Option<(i32, i32, Vec<u8>)> {
    let file = cache_file(path, width);
    if let Some(c) = file.as_deref().and_then(load) {
        return Some(c);
    }
    let doc = crate::pdf::open_raw(path, None).ok()?;
    let (w, h, data) = render::page_image(&doc, 0, width, None, 0)?;
    if let Some(f) = file {
        store(&f, w, h, &data);
    }
    Some((w, h, data))
}

type Jobs = Arc<Mutex<(Vec<(u64, PathBuf, i32)>, bool)>>;

/// Requests for covers. One thread works through them and ends when none are left.
#[derive(Default)]
pub struct Covers(Jobs);

impl Covers {
    pub fn add(&self, req: u64, path: PathBuf, width: i32, tx: &Sender<Msg>) {
        let mut q = self.0.lock().unwrap();
        q.0.push((req, path, width));
        if std::mem::replace(&mut q.1, true) {
            return;
        }
        let (jobs, tx) = (self.0.clone(), tx.clone());
        let _ = std::thread::Builder::new().name("covers".into()).spawn(move || {
            loop {
                let (req, path, width) = {
                    let mut q = jobs.lock().unwrap();
                    if q.0.is_empty() {
                        q.1 = false;
                        break;
                    }
                    q.0.remove(0)
                };
                let (w, h, data) = cover(&path, width).unwrap_or_default();
                if !render::send(&tx, Msg::Thumb(Thumb { req, w, h, data })) {
                    return;
                }
            }
            prune();
        });
    }
}

/// Keep the newest covers only.
fn prune() {
    const KEEP: usize = 60;
    let Some(entries) = dir().and_then(|d| std::fs::read_dir(d).ok()) else { return };
    let mut all: Vec<_> = entries.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort();
    for (_, p) in all.iter().rev().skip(KEEP) {
        let _ = std::fs::remove_file(p);
    }
}
