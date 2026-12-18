//! Embeds `../dashboardv1/dist` as a static table, or an empty table when it is missing.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const DIST: &str = "../dashboardv1/dist";

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("json" | "map") => "application/json",
        _ => "application/octet-stream",
    }
}

/// Collects every regular file under `dir` in sorted order and skips symlinks.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries = std::fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn main() {
    println!("cargo:rerun-if-changed={DIST}");
    let dist = Path::new(DIST);
    let mut files = Vec::new();
    if dist.is_dir() {
        if let Err(error) = collect(dist, &mut files) {
            panic!("cannot read {DIST}: {error}");
        }
    }
    let mut table = String::from("pub static ASSETS: &[(&str, &str, &[u8])] = &[\n");
    for file in &files {
        let Ok(relative) = file.strip_prefix(dist) else {
            continue;
        };
        let Some(key) = relative.to_str() else {
            panic!("file name is not UTF-8: {}", file.display());
        };
        let absolute = match std::fs::canonicalize(file) {
            Ok(absolute) => absolute,
            Err(error) => panic!("cannot resolve {}: {error}", file.display()),
        };
        let _ = writeln!(
            table,
            "    ({:?}, {:?}, include_bytes!({:?})),",
            key.replace('\\', "/"),
            content_type(file),
            absolute.to_string_lossy()
        );
    }
    table.push_str("];\n");
    let Some(out_dir) = std::env::var_os("OUT_DIR") else {
        panic!("OUT_DIR is not set");
    };
    let target = Path::new(&out_dir).join("embedded_assets.rs");
    if let Err(error) = std::fs::write(&target, table) {
        panic!("cannot write {}: {error}", target.display());
    }
}
