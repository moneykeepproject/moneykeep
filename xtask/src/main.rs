//! `cargo xtask <task>`
//!
//! - `ci`           names, fmt check, clippy (warnings denied), tests, layering, wasm
//!   build of the phone client, the service worker's Node test, licence policy
//! - `layering`     layering check only
//! - `names`        no removed names outside the allow-listed files (branding.md)
//! - `capture-icons` regenerate the phone app's icons from the calculator drawing
//! - `dist-capture` build the phone app with Trunk and the capture server with it
//!   embedded (mobile-capture.md revision 2, section D)
//! - `release`      the phone app, the server with it, the desktop app, the CLI and
//!   keep-mcp in release mode, into `dist/MoneyKeep-<version>/` with the licences
//!   and `version.json`; `--dry-run` lists the steps (release-packaging.md)
//! - `installer`    (Windows) `release`, then the setup with NSIS's `makensis`:
//!   `dist/moneykeep-<version>-windows-x64-setup.exe` and `dist/SHA256SUMS.txt`

#![allow(clippy::print_stdout)]

mod layering;
mod names;
mod release;

use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let rest: Vec<String> = std::env::args().skip(2).collect();
    let result = match task.as_str() {
        "ci" => ci(),
        "layering" => step("layering", layering::check),
        "names" => step("names", names::check),
        "dist-capture" => dist_capture(),
        "capture-icons" => capture_icons(),
        "release" => release::release(&rest),
        "installer" => release::installer(&rest),
        _ => {
            eprintln!(
                "usage: cargo xtask <ci|layering|names|dist-capture|capture-icons|release [--dry-run] [--out DIR]|installer [--skip-release]>"
            );
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("\nxtask failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn ci() -> Result<(), String> {
    step("names", names::check)?;
    cargo("fmt", &["fmt", "--all", "--", "--check"])?;
    cargo(
        "clippy",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    // The phone client's browser layer, type-checked natively (mobile-capture.md).
    cargo(
        "clippy (capture web layer)",
        &[
            "clippy",
            "-p",
            "moneykeep-capture",
            "--features",
            "web-check",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    // The optional MCP server program (mcp-server.md revision 3).
    cargo("build keep-mcp", &["build", "-p", "keep-mcp"])?;
    cargo("test", &["test", "--workspace"])?;
    step("layering", layering::check)?;
    wasm_build()?;
    service_worker_test()?;
    installer_script_note();
    licence_policy()?;
    println!("\nxtask ci: all checks passed");
    Ok(())
}

const WASM: &str = "wasm32-unknown-unknown";

/// Whether the standard library for `target` is installed in the active toolchain.
fn target_installed(target: &str) -> bool {
    Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .is_some_and(|root| {
            std::path::Path::new(&root)
                .join("lib/rustlib")
                .join(target)
                .join("lib")
                .is_dir()
        })
}

/// mobile-capture.md AT17: build the phone client for wasm32, installing the target
/// when it is missing; skipped with a clear message only when it cannot be installed.
fn wasm_build() -> Result<(), String> {
    if !target_installed(WASM) {
        let added = Command::new("rustup")
            .args(["target", "add", WASM])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !added || !target_installed(WASM) {
            println!(
                "==> wasm build: SKIPPED (the {WASM} target is not installed and `rustup target add {WASM}` failed in this environment; the browser layer was type-checked natively with --features web-check)"
            );
            return Ok(());
        }
    }
    cargo(
        "wasm build",
        &["build", "-p", "moneykeep-capture", "--target", WASM],
    )
}

/// mobile-capture.md revision 3: write the phone app's icons (the calculator
/// drawing, crates/mk-ui) into apps/moneykeep-capture/web/icons.
fn capture_icons() -> Result<(), String> {
    println!("==> capture icons");
    let status = Command::new(env!("CARGO"))
        .args(["test", "-p", "mk-ui", "--test", "capture_icons"])
        .env("MK_UPDATE_ICONS", "1")
        .status()
        .map_err(|e| format!("failed to start cargo: {e}"))?;
    if status.success() {
        println!("icons written to apps/moneykeep-capture/web/icons");
        Ok(())
    } else {
        Err("generating the icons failed".into())
    }
}

/// release-packaging.md RP6 runs in `cargo test` (xtask's tests) when makensis is
/// installed; say so when it is not.
fn installer_script_note() {
    if release::find_makensis().is_none() {
        println!(
            "==> installer script: SKIPPED (makensis is not installed; installer/moneykeep.nsi was not compiled)"
        );
    } else {
        println!("==> installer script: compiled by xtask's test rp6_installer_script_compiles");
    }
}

fn tool_runs(program: &str, arg: &str) -> bool {
    Command::new(program)
        .arg(arg)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// mobile-capture.md revision 2, section D: install the wasm32 target and Trunk when
/// missing, build the phone app into `apps/moneykeep-capture/dist`, then build
/// `moneykeep-server` (release) with `MK_CAPTURE_DIST` pointing at it so the app is
/// embedded. Each step that cannot run says why and what to do.
fn dist_capture() -> Result<(), String> {
    let root = release::workspace_root()?;
    let dist = phone_app(&root)?;
    dist_capture_server(&root, &dist)
}

/// The phone app built with Trunk into `apps/moneykeep-capture/dist` (installing the
/// wasm32 target and Trunk when missing); returns that folder.
pub(crate) fn phone_app(root: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let app_dir = root.join("apps/moneykeep-capture");
    let dist = app_dir.join("dist");
    println!("==> wasm32 target");
    if !target_installed(WASM) {
        let added = Command::new("rustup")
            .args(["target", "add", WASM])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !added || !target_installed(WASM) {
            return Err(format!(
                "the {WASM} target is not installed and `rustup target add {WASM}` failed. \
                 Install it (rustup target add {WASM}) on a computer with internet access and run \
                 `cargo xtask dist-capture` (or `release`) again. The server built without the phone app serves a \
                 page that says so."
            ));
        }
    }
    println!("==> trunk");
    if !tool_runs("trunk", "--version") {
        println!("trunk is missing; installing it with `cargo install trunk --locked`");
        let ok = Command::new(env!("CARGO"))
            .args(["install", "trunk", "--locked"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok || !tool_runs("trunk", "--version") {
            return Err(
                "Trunk could not be installed (`cargo install trunk --locked` failed). Install it \
                 from https://trunkrs.dev and run `cargo xtask dist-capture` (or `release`) again."
                    .into(),
            );
        }
    }
    println!("==> phone app (trunk build --release)");
    let ok = Command::new("trunk")
        .args(["build", "--release"])
        .current_dir(&app_dir)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok || !dist.join("index.html").is_file() {
        return Err(format!(
            "`trunk build --release` in {} did not produce dist/index.html",
            app_dir.display()
        ));
    }
    Ok(dist)
}

fn dist_capture_server(root: &std::path::Path, dist: &std::path::Path) -> Result<(), String> {
    println!("==> moneykeep-server with the phone app embedded");
    // Built in its own target folder (revision 4): a service still running the
    // program in target/release keeps that file locked on Windows, so the build
    // must not need to replace it.
    let build_dir = root.join("target").join("capture-build");
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "--release",
            "-p",
            "moneykeep-server",
            "--target-dir",
        ])
        .arg(&build_dir)
        .env("MK_CAPTURE_DIST", dist)
        .current_dir(root)
        .status()
        .map_err(|e| format!("failed to start cargo: {e}"))?;
    if !status.success() {
        return Err("building moneykeep-server failed".into());
    }
    let name = server_program_name();
    let built = build_dir.join("release").join(name);
    let release = root.join("target").join("release");
    let dest = place_server(&built, &release, now_secs())?;
    println!(
        "\nxtask dist-capture: {} serves the phone app (built from {})",
        dest.display(),
        dist.display()
    );
    let service = Command::new(&dest)
        .args(["services", "status"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .and_then(|v| {
            v.get("server_path")
                .and_then(|p| p.as_str())
                .map(str::to_owned)
        });
    println!(
        "{}",
        update_guidance(service.as_deref(), &root.join("target"))
    );
    Ok(())
}

fn server_program_name() -> &'static str {
    if cfg!(windows) {
        "moneykeep-server.exe"
    } else {
        "moneykeep-server"
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Put the built program next to the desktop program (`release`). A copy that is
/// still running (and so locked on Windows) cannot be deleted but can be renamed: it
/// is set aside as `<name>.old-<secs>` and removed by a later run.
fn place_server(
    built: &std::path::Path,
    release: &std::path::Path,
    secs: u64,
) -> Result<std::path::PathBuf, String> {
    let name = built
        .file_name()
        .ok_or("the built program has no file name")?
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(release)
        .map_err(|e| format!("cannot create {}: {e}", release.display()))?;
    // Earlier set-aside copies that are no longer running.
    if let Ok(entries) = std::fs::read_dir(release) {
        for e in entries.flatten() {
            if e.file_name()
                .to_string_lossy()
                .starts_with(&format!("{name}.old-"))
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let dest = release.join(&name);
    if dest.exists() && std::fs::remove_file(&dest).is_err() {
        let aside = release.join(format!("{name}.old-{secs}"));
        std::fs::rename(&dest, &aside).map_err(|e| {
            format!(
                "{} is in use and could not be set aside ({e}). Press Update now in MoneyKeep, or restart the computer, then run cargo xtask dist-capture again.",
                dest.display()
            )
        })?;
    }
    std::fs::copy(built, &dest).map_err(|e| format!("cannot copy to {}: {e}", dest.display()))?;
    Ok(dest)
}

/// What to do next: press Update server, and, when the service still runs the
/// program in the build folder, that Update server moves it to the install folder.
fn update_guidance(service_path: Option<&str>, target: &std::path::Path) -> String {
    let in_build = service_path.is_some_and(|p| {
        let p = std::path::Path::new(p);
        let canon = |x: &std::path::Path| x.canonicalize().unwrap_or_else(|_| x.to_path_buf());
        canon(p).starts_with(canon(target))
    });
    if in_build {
        format!(
            "Built — open MoneyKeep and press Update now (Settings > Phone capture). The capture service still runs the program in the build folder ({}); Update now moves it to its own copy in the install folder, so later builds never touch the running program.",
            service_path.unwrap_or_default()
        )
    } else {
        "Built — open MoneyKeep and press Update now (Settings > Phone capture).".to_owned()
    }
}

/// mobile-capture.md AT32 and revision 9 (tests 61, 66): the phone app's service
/// worker and page script, tested with Node when available.
fn service_worker_test() -> Result<(), String> {
    if !tool_runs("node", "--version") {
        println!(
            "==> phone page scripts test: SKIPPED (Node.js is not installed; apps/moneykeep-capture/web/sw.js and shell.js are untested here)"
        );
        return Ok(());
    }
    println!("==> phone page scripts test (service worker, shell)");
    let status = Command::new("node")
        .args([
            "--test",
            "apps/moneykeep-capture/tests-js/sw.test.mjs",
            "apps/moneykeep-capture/tests-js/shell.test.mjs",
        ])
        .status()
        .map_err(|e| format!("phone page scripts test: failed to start node: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("phone page scripts test failed".into())
    }
}

fn licence_policy() -> Result<(), String> {
    let installed = Command::new(env!("CARGO"))
        .args(["deny", "--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if installed {
        cargo(
            "licence policy",
            &["deny", "check", "licenses", "bans", "sources"],
        )
    } else if std::env::var_os("CI").is_some() {
        Err("cargo-deny is required in CI: cargo install cargo-deny --locked".into())
    } else {
        println!(
            "==> licence policy: SKIPPED (cargo-deny not installed; \
             run `cargo install cargo-deny --locked`)"
        );
        Ok(())
    }
}

fn cargo(label: &str, args: &[&str]) -> Result<(), String> {
    println!("==> {label}");
    let status = Command::new(env!("CARGO"))
        .args(args)
        .status()
        .map_err(|e| format!("{label}: failed to start cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{label} failed"))
    }
}

fn step(label: &str, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    println!("==> {label}");
    f().map_err(|e| format!("{label}:\n{e}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// mobile-capture.md revision 4: the built program is placed next to the desktop
    /// program; an existing copy is replaced, earlier set-aside copies are removed.
    #[test]
    fn places_the_built_server() {
        let d = scratch("place");
        let built = d.join("build").join("moneykeep-server");
        std::fs::create_dir_all(built.parent().unwrap()).unwrap();
        std::fs::write(&built, b"NEW").unwrap();
        let release = d.join("release");
        std::fs::create_dir_all(&release).unwrap();
        std::fs::write(release.join("moneykeep-server"), b"OLD").unwrap();
        std::fs::write(release.join("moneykeep-server.old-1"), b"OLDER").unwrap();
        let dest = place_server(&built, &release, 2).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"NEW");
        assert!(!release.join("moneykeep-server.old-1").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn guidance_mentions_the_build_folder_service() {
        let d = scratch("guide");
        let target = d.join("target");
        std::fs::create_dir_all(target.join("release")).unwrap();
        let in_build = target.join("release").join("moneykeep-server");
        let g = update_guidance(Some(&in_build.display().to_string()), &target);
        assert!(
            g.starts_with(
                "Built — open MoneyKeep and press Update now (Settings > Phone capture)."
            ),
            "{g}"
        );
        assert!(
            g.contains("still runs the program in the build folder"),
            "{g}"
        );
        let g = update_guidance(Some("/opt/elsewhere/moneykeep-server"), &target);
        assert_eq!(
            g,
            "Built — open MoneyKeep and press Update now (Settings > Phone capture)."
        );
        assert_eq!(update_guidance(None, &target), g);
        let _ = std::fs::remove_dir_all(&d);
    }
}
