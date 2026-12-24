//! Compiles the Qt side: cpp/shell.cpp with its moc output, and qml/ + fonts as Qt resources.

use std::path::{Path, PathBuf};
use std::process::Command;

fn pkg_config(args: &[&str]) -> Vec<String> {
    let out = Command::new("pkg-config").args(args).output().expect("pkg-config is needed to build docview");
    if !out.status.success() {
        panic!("Qt 6 development files not found: {}", String::from_utf8_lossy(&out.stderr));
    }
    String::from_utf8_lossy(&out.stdout).split_whitespace().map(String::from).collect()
}

fn run(cmd: &mut Command) {
    let ok = cmd.status().unwrap_or_else(|e| panic!("{cmd:?}: {e}")).success();
    assert!(ok, "{cmd:?} failed");
}

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let libexec = pkg_config(&["--variable=libexecdir", "Qt6Core"]).pop().unwrap_or("/usr/lib/qt6".into());
    let tool = |name: &str| Path::new(&libexec).join(name);

    // Resources: qrc:/qml/*.qml and qrc:/fonts/*.
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for (dir, prefix, ext) in [("qml", "qml", "qml"), ("data/fonts", "fonts", "ttf")] {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.extension().is_some_and(|e| e == ext) {
                files.push((format!("{prefix}/{}", f.file_name().unwrap().to_string_lossy()), std::fs::canonicalize(&f).unwrap()));
            }
        }
        println!("cargo:rerun-if-changed={dir}");
    }
    files.sort();
    let list: String = files.iter().map(|(a, f)| format!("<file alias=\"{a}\">{}</file>", f.display())).collect();
    let qrc = out.join("docview.qrc");
    std::fs::write(&qrc, format!("<RCC><qresource prefix=\"/\">{list}</qresource></RCC>")).unwrap();
    run(Command::new(tool("rcc")).args(["--name", "docview", "-o"]).arg(out.join("qrc_docview.cpp")).arg(&qrc));
    run(Command::new(tool("moc")).arg("cpp/shell.cpp").arg("-o").arg(out.join("shell.moc")));

    const MODULES: &[&str] = &["Qt6Quick", "Qt6Qml", "Qt6Gui", "Qt6DBus", "Qt6Core"];
    let mut build = cxx_build::bridge("src/bridge.rs");
    build.file("cpp/shell.cpp").file(out.join("qrc_docview.cpp")).include("cpp").include(&out).std("c++20").flag("-fPIC");
    build.define("QT_NO_DEBUG", None).warnings(false).flag_if_supported("-Wno-deprecated-declarations").flag_if_supported("-Wno-maybe-uninitialized");
    for f in pkg_config(&[&["--cflags"], MODULES].concat()) {
        build.flag(f);
    }
    build.compile("docview-shell");
    for l in pkg_config(&[&["--libs"], MODULES].concat()) {
        if let Some(l) = l.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={l}");
        } else if let Some(d) = l.strip_prefix("-L") {
            println!("cargo:rustc-link-search={d}");
        }
    }
    println!("cargo:rerun-if-changed=cpp");
    println!("cargo:rerun-if-changed=src/bridge.rs");
    println!("cargo:rerun-if-changed=build.rs");
}
