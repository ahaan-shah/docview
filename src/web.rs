//! Rules for web pages. The page itself is shown by Qt WebEngine (qml/Web.qml), which is
//! loaded when the first HTML file is opened; nothing of it is in memory for PDFs.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};

/// Chromium switches. Pages get no network at all: every request goes to a proxy that refuses
/// connections (port 9 on loopback, loopback addresses included), names never resolve, and
/// WebRTC may not use UDP outside the proxy. The rest keeps memory down.
pub const FLAGS: &str = concat!(
    "--proxy-server=http://127.0.0.1:9 --proxy-bypass-list=<-loopback> ",
    "--host-resolver-rules=\"MAP * ~NOTFOUND\" ",
    "--force-webrtc-ip-handling-policy=disable_non_proxied_udp ",
    "--disable-background-networking --disable-component-update --no-pings ",
    "--js-flags=--max-semi-space-size=1,--optimize-for-size --num-raster-threads=2 ",
    // The low-end mode would also paint in 16-bit color.
    "--enable-low-end-device-mode --disable-rgba-4444-textures"
);

/// Files shown as web pages: by extension, or by content for files without one.
pub fn is_html(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "html" | "htm" | "xhtml" | "xht" | "shtml") {
        return true;
    }
    if ext == "pdf" {
        return false;
    }
    let mut head = [0u8; 512];
    let n = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    let s = String::from_utf8_lossy(&head[..n]).to_ascii_lowercase();
    let s = s.trim_start_matches('\u{feff}').trim_start();
    s.starts_with("<!doctype html") || s.starts_with("<html")
}

/// Schemes a page may load in docview. Everything else (http, https, ftp, mailto, ...) is
/// handed to the user's browser or mail app instead.
pub fn is_local(uri: &str) -> bool {
    let scheme = uri.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
    matches!(scheme.as_str(), "file" | "about" | "data" | "blob")
}

/// The file a file:// address names, without its #fragment or ?query.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let end = uri.find(['#', '?']).unwrap_or(uri.len());
    uri.starts_with("file:").then(|| glib::filename_from_uri(&uri[..end]).ok().map(|(p, _)| p)).flatten()
}

/// What pages stored under docview 0.1 (WebKitGTK), as a script that sets the keys the new
/// store does not have. Quiz progress and the like live there. The old files are only read.
pub fn import_script() -> Option<String> {
    let root = dirs::data_dir()?.join("docview/storage");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for a in std::fs::read_dir(root).ok()?.flatten() {
        for b in std::fs::read_dir(a.path()).into_iter().flatten().flatten() {
            let f = b.path().join("LocalStorage/localstorage.sqlite3");
            if let Ok(m) = std::fs::metadata(&f) {
                found.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), f));
            }
        }
    }
    found.sort();
    let mut items = std::collections::BTreeMap::new();
    for (_, f) in found {
        items.extend(read_store(&f).unwrap_or_default());
    }
    if items.is_empty() {
        return None;
    }
    let json = serde_json::to_string(&items).ok()?;
    Some(format!("(()=>{{const old={json};for(const k in old)if(localStorage.getItem(k)===null)localStorage.setItem(k,old[k])}})()"))
}

/// Key / value pairs of a WebKit localStorage database (values are UTF-16 blobs). SQLite is
/// looked up at run time: this runs once, and only where docview 0.1 was used.
fn read_store(db: &Path) -> Option<Vec<(String, String)>> {
    type Open = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
    type Prepare = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
    type Call = unsafe extern "C" fn(*mut c_void) -> c_int;
    type Col = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void;
    type ColN = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
    // Work on a copy, so the original is never locked or touched (a write-ahead log included).
    let tmp = std::env::temp_dir().join(format!("docview-import-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).ok()?;
    let copy = tmp.join("s.sqlite3");
    std::fs::copy(db, &copy).ok()?;
    let side = |p: &Path, ext: &str| PathBuf::from(format!("{}{ext}", p.to_string_lossy()));
    let _ = std::fs::copy(side(db, "-wal"), side(&copy, "-wal"));
    let mut out = Vec::new();
    unsafe {
        let h = libc::dlopen(c"libsqlite3.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
        let sym = |n: &CStr| {
            let p = if h.is_null() { std::ptr::null_mut() } else { libc::dlsym(h, n.as_ptr()) };
            (!p.is_null()).then_some(p)
        };
        let mut run = || -> Option<()> {
            let open: Open = std::mem::transmute(sym(c"sqlite3_open_v2")?);
            let prepare: Prepare = std::mem::transmute(sym(c"sqlite3_prepare_v2")?);
            let step: Call = std::mem::transmute(sym(c"sqlite3_step")?);
            let finalize: Call = std::mem::transmute(sym(c"sqlite3_finalize")?);
            let close: Call = std::mem::transmute(sym(c"sqlite3_close")?);
            let blob: Col = std::mem::transmute(sym(c"sqlite3_column_blob")?);
            let text: Col = std::mem::transmute(sym(c"sqlite3_column_text")?);
            let bytes: ColN = std::mem::transmute(sym(c"sqlite3_column_bytes")?);
            let (mut d, mut st) = (std::ptr::null_mut(), std::ptr::null_mut());
            let path = CString::new(copy.to_string_lossy().as_bytes()).ok()?;
            if open(path.as_ptr(), &mut d, 2, std::ptr::null()) == 0
                && prepare(d, c"SELECT key, value FROM ItemTable".as_ptr(), -1, &mut st, std::ptr::null_mut()) == 0 {
                    while step(st) == 100 {
                        let k = text(st, 0) as *const u8;
                        let k = if k.is_null() { &[][..] } else { std::slice::from_raw_parts(k, bytes(st, 0) as usize) };
                        let v = blob(st, 1) as *const u8;
                        let v = if v.is_null() { &[][..] } else { std::slice::from_raw_parts(v, bytes(st, 1) as usize) };
                        let v: Vec<u16> = v.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                        out.push((String::from_utf8_lossy(k).into_owned(), String::from_utf16_lossy(&v)));
                    }
                    finalize(st);
                }
            close(d);
            Some(())
        };
        run();
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_detection() {
        let dir = std::env::temp_dir().join(format!("docview-web-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("page");
        std::fs::write(&a, "\u{feff}  <!DOCTYPE html><title>x</title>").unwrap();
        let b = dir.join("notes");
        std::fs::write(&b, "%PDF-1.7").unwrap();
        assert!(is_html(&a));
        assert!(!is_html(&b));
        assert!(is_html(Path::new("/nonexistent/x.HTM")));
        assert!(!is_html(Path::new("/nonexistent/x.pdf")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_local_schemes_load() {
        assert!(is_local("file:///tmp/a.html#top"));
        assert!(is_local("about:blank"));
        for u in ["https://example.com", "HTTP://example.com", "mailto:someone@example.com", "javascript-ish", "ws://x", "chrome://gpu"] {
            assert!(!is_local(u), "{u}");
        }
    }

    #[test]
    fn paths_from_addresses() {
        assert_eq!(path_of("file:///tmp/a%20b.html#top"), Some(PathBuf::from("/tmp/a b.html")));
        assert_eq!(path_of("https://example.com/a.html"), None);
    }
}
