//! The build's version for the capture server's health answer and the desktop's
//! comparison (mobile-capture.md revision 4): `<package version>+<commit time>.<commit>`
//! from git when the source is a git checkout, else the package version alone.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn main() {
    let pkg = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    // Rebuild when the checked-out commit changes.
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        let dir = Path::new(&dir);
        println!("cargo:rerun-if-changed={}", dir.join("HEAD").display());
        println!(
            "cargo:rerun-if-changed={}",
            dir.join("packed-refs").display()
        );
        if let Some(head) = git(&["symbolic-ref", "-q", "HEAD"]) {
            println!("cargo:rerun-if-changed={}", dir.join(head).display());
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    let version = match (
        git(&["log", "-1", "--format=%ct"]),
        git(&["rev-parse", "--short=12", "HEAD"]),
    ) {
        (Some(time), Some(commit)) => format!("{pkg}+{time}.{commit}"),
        _ => pkg,
    };
    println!("cargo:rustc-env=MK_BUILD_VERSION={version}");
}
