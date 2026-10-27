//! Embeds the phone app's built files (mobile-capture.md revision 2, section D).
//!
//! `cargo xtask dist-capture` builds the phone app with Trunk into
//! `apps/moneykeep-capture/dist` and then builds this server with `MC_CAPTURE_DIST`
//! pointing at that folder. Without the variable (ordinary builds and tests) nothing
//! is embedded and the server serves a page explaining how to build it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            walk(root, &path, out)?;
        } else if kind.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((format!("/{rel}"), path));
        }
    }
    Ok(())
}

fn main() {
    println!("cargo:rerun-if-env-changed=MC_CAPTURE_DIST");
    println!("cargo:rerun-if-changed=build.rs");
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    if let Some(dir) = std::env::var_os("MC_CAPTURE_DIST").filter(|d| !d.is_empty()) {
        let dir = PathBuf::from(dir);
        if dir.join("index.html").is_file() {
            println!("cargo:rerun-if-changed={}", dir.display());
            if let Err(e) = walk(&dir, &dir, &mut files) {
                println!("cargo:warning=the phone app could not be embedded: {e}");
                files.clear();
            }
        } else {
            println!(
                "cargo:warning=MC_CAPTURE_DIST={} has no index.html; the phone app is not embedded",
                dir.display()
            );
        }
    }
    files.sort();
    let mut code = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &files {
        let abs = abs.canonicalize().unwrap_or_else(|_| abs.clone());
        let _ = writeln!(
            code,
            "    ({rel:?}, include_bytes!({:?})),",
            abs.display().to_string()
        );
    }
    code.push_str("];\n");
    let Some(out) = std::env::var_os("OUT_DIR") else {
        println!("cargo:warning=OUT_DIR is not set");
        return;
    };
    if let Err(e) = std::fs::write(Path::new(&out).join("phone_app.rs"), code) {
        println!("cargo:warning=cannot write phone_app.rs: {e}");
    }
}
