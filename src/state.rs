//! Remembered state: recent files and the last position in each document.
//! ~/.local/state/docview/state.json, written on close and when switching documents.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 30;
const MAX_POSITIONS: usize = 300;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Position {
    pub page: usize,
    /// Fraction of the page scrolled past the top of the view (0..1).
    pub offset: f64,
    /// None when a fit mode was active.
    pub zoom: Option<f64>,
    pub fit: String,
    pub dual: bool,
    pub continuous: bool,
    #[serde(default)]
    pub rotation: u32,
    /// Pages in the document, to show how far along it is.
    #[serde(default)]
    pub pages: usize,
    /// Seconds since the epoch, used to drop the oldest entries.
    pub at: u64,
}

/// Where a web page was left.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WebPlace {
    pub y: f64,
    pub zoom: f64,
    /// How far down the page that is (0..1).
    #[serde(default)]
    pub progress: f64,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct State {
    pub recent: Vec<PathBuf>,
    pub positions: BTreeMap<String, Position>,
    pub web: BTreeMap<String, WebPlace>,
    pub sidebar: bool,
    /// What pages stored under WebKitGTK (docview 0.1) was copied over.
    pub web_imported: bool,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_local_dir)?.join("docview").join("state.json"))
}

pub fn load() -> State {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

impl State {
    pub fn save(&self) {
        if let Some(p) = path()
            && let Ok(text) = serde_json::to_string(self) {
                let _ = atomic_write(&p, text.as_bytes());
            }
    }

    pub fn touch_recent(&mut self, file: &Path) {
        self.recent.retain(|p| p != file);
        self.recent.insert(0, file.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    /// Recent files that still exist.
    pub fn recent_existing(&self) -> Vec<PathBuf> {
        self.recent.iter().filter(|p| p.exists()).cloned().collect()
    }

    pub fn set_position(&mut self, file: &Path, mut pos: Position) {
        pos.at = now();
        self.positions.insert(file.to_string_lossy().into_owned(), pos);
        drop_oldest(&mut self.positions, |p| p.at);
    }

    pub fn set_web_place(&mut self, file: &Path, mut place: WebPlace) {
        place.at = now();
        self.web.insert(file.to_string_lossy().into_owned(), place);
        drop_oldest(&mut self.web, |p| p.at);
    }

    pub fn web_place(&self, file: &Path) -> Option<&WebPlace> {
        self.web.get(file.to_string_lossy().as_ref())
    }

    pub fn position(&self, file: &Path) -> Option<&Position> {
        self.positions.get(file.to_string_lossy().as_ref())
    }
}

fn drop_oldest<T>(map: &mut BTreeMap<String, T>, at: impl Fn(&T) -> u64) {
    while map.len() > MAX_POSITIONS {
        let Some(k) = map.iter().min_by_key(|(_, v)| at(v)).map(|(k, _)| k.clone()) else { return };
        map.remove(&k);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Write to a temporary file, then rename over the target.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("bad path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{}.tmp{}", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(page: usize) -> Position {
        Position { page, offset: 0.0, zoom: None, fit: "width".into(), dual: false, continuous: true, rotation: 0, pages: 0, at: 0 }
    }

    #[test]
    fn recent_is_deduplicated_and_capped() {
        let mut s = State::default();
        for i in 0..40 {
            s.touch_recent(Path::new(&format!("/tmp/{i}.pdf")));
        }
        s.touch_recent(Path::new("/tmp/5.pdf"));
        assert_eq!(s.recent.len(), MAX_RECENT);
        assert_eq!(s.recent[0], PathBuf::from("/tmp/5.pdf"));
        assert_eq!(s.recent.iter().filter(|p| p.ends_with("5.pdf")).count(), 1);
    }

    #[test]
    fn positions_roundtrip() {
        let mut s = State::default();
        s.set_position(Path::new("/a.pdf"), pos(7));
        let back: State = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.position(Path::new("/a.pdf")).unwrap().page, 7);
    }
}
