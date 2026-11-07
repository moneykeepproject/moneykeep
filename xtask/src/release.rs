//! `cargo xtask release` and `cargo xtask installer` (release-packaging.md).
//!
//! - `release [--dry-run] [--out DIR]`: the phone app (wasm, Trunk), then the capture
//!   server with it embedded, the desktop app, the CLI and keep-mcp, all in release
//!   mode from this checkout, copied into `DIR/MoneyKeep-<version>/` (default
//!   `dist/`) with the licences and `version.json`. `--dry-run` builds nothing: it
//!   lists the steps and files and writes only `version.json`.
//! - `installer [--skip-release]` (Windows): `release`, then `makensis` on
//!   `installer/moneykeep.nsi`, giving `dist/MoneyKeep-Setup-<version>.exe`; signed
//!   with `signtool` when `MK_SIGN_CERT` and `MK_SIGN_PASSWORD` are set.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../../crates/mk-capture-api/build/capture_version.rs"]
mod capture_version;

/// The programs in a release: (cargo package, program name without `.exe`).
pub const PROGRAMS: [(&str, &str); 4] = [
    ("moneykeep-app", "moneykeep-app"),
    ("moneykeep-server", "moneykeep-server"),
    ("moneykeep-cli", "moneykeep"),
    ("keep-mcp", "keep-mcp"),
];

/// The documents shipped beside the programs.
pub const DOCUMENTS: [&str; 4] = ["LICENSE-APACHE", "LICENSE-MIT", "NOTICE", "ATTRIBUTION.md"];

/// What `release` will make.
#[derive(Debug, Clone)]
pub struct Plan {
    pub version: String,
    pub capture_version: String,
    pub commit: Option<String>,
    pub built: String,
    /// `<out>/MoneyKeep-<version>`.
    pub folder: PathBuf,
    /// (source, file name in the folder)
    pub files: Vec<(PathBuf, String)>,
    pub steps: Vec<String>,
}

pub fn workspace_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "xtask has no parent folder".to_owned())
}

/// `name` with this system's program suffix (`.exe` on Windows).
pub fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Days since 1970-01-01 as (year, month, day) (the proleptic Gregorian calendar).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Unix seconds as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn rfc3339(secs: i64) -> String {
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// When the build was made: `SOURCE_DATE_EPOCH` when set (reproducible builds),
/// otherwise now.
fn built_secs() -> i64 {
    std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        })
}

/// The plan for `root`, with the release folder under `out`.
pub fn plan(root: &Path, out: &Path) -> Result<Plan, String> {
    let cargo = OsString::from(env!("CARGO"));
    let capture_version::Computed {
        capture_version,
        paths,
        note,
        ..
    } = capture_version::compute(
        &cargo,
        &root.join("Cargo.toml"),
        root,
        env!("CARGO_PKG_VERSION"),
    )?;
    if let Some(n) = note {
        println!("note: {n}");
    }
    let version = capture_version::package_version_of(&capture_version).to_owned();
    let folder = out.join(format!("MoneyKeep-{version}"));
    let release = root.join("target").join("release");
    let mut files: Vec<(PathBuf, String)> = PROGRAMS
        .iter()
        .map(|(_, name)| (release.join(exe(name)), exe(name)))
        .collect();
    files.extend(DOCUMENTS.iter().map(|d| (root.join(d), (*d).to_owned())));
    let packages: Vec<&str> = PROGRAMS.iter().map(|(p, _)| *p).collect();
    let steps = vec![
        format!(
            "phone app: install the {} target and Trunk when missing, then trunk build --release in apps/moneykeep-capture",
            crate::WASM
        ),
        format!(
            "cargo build --release -p {} (MK_CAPTURE_DIST=apps/moneykeep-capture/dist: the server embeds the phone app)",
            packages.join(" -p ")
        ),
        format!(
            "check: moneykeep-server version reports capture_version {capture_version} with the phone app"
        ),
        format!("copy the programs and documents into {}", folder.display()),
        format!(
            "write version.json (capture version over: {})",
            paths.join(", ")
        ),
    ];
    Ok(Plan {
        version,
        capture_version,
        commit: git(root, &["rev-parse", "HEAD"]),
        built: rfc3339(built_secs()),
        folder,
        files,
        steps,
    })
}

/// `version.json`: `{"version", "capture_version", "commit", "built"}`.
pub fn version_json(p: &Plan) -> serde_json::Value {
    serde_json::json!({
        "version": p.version,
        "capture_version": p.capture_version,
        "commit": p.commit,
        "built": p.built,
    })
}

fn write_version(p: &Plan) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&p.folder)
        .map_err(|e| format!("cannot create {}: {e}", p.folder.display()))?;
    let path = p.folder.join("version.json");
    let text = serde_json::to_string_pretty(&version_json(p)).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n")
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// `cargo xtask release`.
pub fn release(args: &[String]) -> Result<(), String> {
    let mut dry_run = false;
    let mut out: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dry-run" => dry_run = true,
            "--out" => out = Some(PathBuf::from(it.next().ok_or("--out needs a folder")?)),
            other => return Err(format!("release: unknown option {other}")),
        }
    }
    let root = workspace_root()?;
    let out = out.unwrap_or_else(|| root.join("dist"));
    run_release(&root, &out, dry_run).map(|_| ())
}

/// Carry out (or, with `dry_run`, list) a release; returns the plan.
pub fn run_release(root: &Path, out: &Path, dry_run: bool) -> Result<Plan, String> {
    let p = plan(root, out)?;
    if dry_run {
        println!("==> release (dry run): MoneyKeep {}", p.version);
        for (i, s) in p.steps.iter().enumerate() {
            println!("  {}. {s}", i + 1);
        }
        println!("  files in {}:", p.folder.display());
        for (_, name) in &p.files {
            println!("    {name}");
        }
        println!("    version.json");
        let v = write_version(&p)?;
        println!(
            "wrote {} (capture_version {})",
            v.display(),
            p.capture_version
        );
        return Ok(p);
    }
    let dist = crate::phone_app(root)?;
    println!("==> release build (server with the phone app, desktop app, CLI, keep-mcp)");
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args(["build", "--release"]);
    for (pkg, _) in PROGRAMS {
        cmd.args(["-p", pkg]);
    }
    let status = cmd
        .env("MK_CAPTURE_DIST", &dist)
        .current_dir(root)
        .status()
        .map_err(|e| format!("failed to start cargo: {e}"))?;
    if !status.success() {
        return Err("the release build failed".into());
    }
    // The server must carry the phone app and this checkout's capture version (the
    // desktop is built from the same checkout in the same build).
    println!("==> check the capture server");
    let server = root.join("target/release").join(exe("moneykeep-server"));
    let out_v = Command::new(&server)
        .arg("version")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", server.display()))?;
    let v: serde_json::Value = serde_json::from_slice(&out_v.stdout)
        .map_err(|e| format!("moneykeep-server version was not understood: {e}"))?;
    if v.get("capture_version").and_then(|c| c.as_str()) != Some(p.capture_version.as_str()) {
        return Err(format!(
            "the built server reports capture version {} but this checkout is {}: a file changed during the build; run cargo xtask release again",
            v.get("capture_version").unwrap_or(&serde_json::Value::Null),
            p.capture_version
        ));
    }
    if v.get("has_app").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err("the built server has no phone app built in".into());
    }
    println!("==> copy into {}", p.folder.display());
    if p.folder.exists() {
        std::fs::remove_dir_all(&p.folder)
            .map_err(|e| format!("cannot empty {}: {e}", p.folder.display()))?;
    }
    std::fs::create_dir_all(&p.folder)
        .map_err(|e| format!("cannot create {}: {e}", p.folder.display()))?;
    for (src, name) in &p.files {
        std::fs::copy(src, p.folder.join(name))
            .map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
    }
    write_version(&p)?;
    println!("\nxtask release: {}", p.folder.display());
    println!("Run MoneyKeep from this folder, or build the installer with cargo xtask installer.");
    Ok(p)
}

// ----- the Windows installer -------------------------------------------------------------

/// `1.2.3` (or `1.2.3-beta`) as the four numbers Windows file versions use.
pub fn version_quad(v: &str) -> String {
    let core = v.split(['-', '+']).next().unwrap_or(v);
    let mut parts: Vec<String> = core
        .split('.')
        .map(|n| {
            n.parse::<u16>()
                .map_or_else(|_| "0".to_owned(), |x| x.to_string())
        })
        .take(4)
        .collect();
    while parts.len() < 4 {
        parts.push("0".into());
    }
    parts.join(".")
}

/// The setup's file name.
pub fn setup_name(version: &str) -> String {
    format!("MoneyKeep-Setup-{version}.exe")
}

/// `makensis`'s arguments (the `-` option form works on Windows and elsewhere).
pub fn makensis_args(
    version: &str,
    source: &Path,
    out_file: &Path,
    script: &Path,
) -> Vec<OsString> {
    let define = |k: &str, v: &str| OsString::from(format!("-D{k}={v}"));
    vec![
        OsString::from("-V2"),
        define("VERSION", version),
        define("VERSION_QUAD", &version_quad(version)),
        define("SOURCE_DIR", &source.display().to_string()),
        define("OUT_FILE", &out_file.display().to_string()),
        script.as_os_str().to_owned(),
    ]
}

/// `makensis` on `PATH`, or in NSIS's usual install folders on Windows.
pub fn find_makensis() -> Option<PathBuf> {
    let name = exe("makensis");
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(&name))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        ["ProgramFiles(x86)", "ProgramFiles"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|d| PathBuf::from(d).join("NSIS").join(&name))
            .find(|p| p.is_file())
    })
}

/// The licence page's text: NOTICE with Windows line ends.
pub fn licence_text(root: &Path) -> Result<String, String> {
    let notice = std::fs::read_to_string(root.join("NOTICE"))
        .map_err(|e| format!("cannot read NOTICE: {e}"))?;
    Ok(notice.replace("\r\n", "\n").replace('\n', "\r\n"))
}

/// The installer's own inputs in the release folder: `licence.txt` and
/// `moneykeep.ico` (the calculator drawing from crates/mk-ui, written by its
/// app_ico test).
fn installer_inputs(root: &Path, folder: &Path) -> Result<(), String> {
    std::fs::write(folder.join("licence.txt"), licence_text(root)?)
        .map_err(|e| format!("cannot write licence.txt: {e}"))?;
    println!("==> icon (moneykeep.ico from the calculator drawing)");
    let ico = folder.join("moneykeep.ico");
    let status = Command::new(env!("CARGO"))
        .args(["test", "-p", "mk-ui", "--test", "app_ico"])
        .env("MK_ICO_OUT", &ico)
        .current_dir(root)
        .status()
        .map_err(|e| format!("failed to start cargo: {e}"))?;
    if !status.success() || !ico.is_file() {
        return Err("making moneykeep.ico failed".into());
    }
    Ok(())
}

/// `signtool` on `PATH`, or the newest one in the Windows SDK.
fn find_signtool() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join("signtool.exe"))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        let kits = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        let mut found: Vec<PathBuf> = std::fs::read_dir(&kits)
            .ok()?
            .flatten()
            .map(|e| e.path().join("x64").join("signtool.exe"))
            .filter(|p| p.is_file())
            .collect();
        found.sort();
        found.pop()
    })
}

/// Signing settings from `MK_SIGN_CERT` (a .pfx) and `MK_SIGN_PASSWORD`, with
/// `MK_SIGN_TIMESTAMP` overriding the timestamp server.
struct Signing {
    tool: PathBuf,
    cert: OsString,
    password: OsString,
    timestamp: String,
}

fn signing() -> Result<Option<Signing>, String> {
    let (Some(cert), Some(password)) = (
        std::env::var_os("MK_SIGN_CERT").filter(|v| !v.is_empty()),
        std::env::var_os("MK_SIGN_PASSWORD").filter(|v| !v.is_empty()),
    ) else {
        return Ok(None);
    };
    let tool = find_signtool().ok_or(
        "MK_SIGN_CERT is set but signtool.exe was not found: install the Windows SDK's signing tools, or put signtool on PATH",
    )?;
    Ok(Some(Signing {
        tool,
        cert,
        password,
        timestamp: std::env::var("MK_SIGN_TIMESTAMP")
            .unwrap_or_else(|_| "http://timestamp.digicert.com".to_owned()),
    }))
}

fn sign(s: &Signing, file: &Path) -> Result<(), String> {
    println!("==> sign {}", file.display());
    let status = Command::new(&s.tool)
        .args([
            "sign",
            "/fd",
            "SHA256",
            "/td",
            "SHA256",
            "/tr",
            &s.timestamp,
            "/f",
        ])
        .arg(&s.cert)
        .arg("/p")
        .arg(&s.password)
        .arg(file)
        .status()
        .map_err(|e| format!("cannot run signtool: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("signing {} failed", file.display()))
    }
}

pub const NO_MAKENSIS: &str = "makensis (NSIS) was not found. Install NSIS 3 from https://nsis.sourceforge.io/Download (or: winget install NSIS.NSIS), open a new terminal, and run cargo xtask installer again.";

/// `cargo xtask installer`.
pub fn installer(args: &[String]) -> Result<(), String> {
    let skip_release = args.iter().any(|a| a == "--skip-release");
    if let Some(other) = args.iter().find(|a| *a != "--skip-release") {
        return Err(format!("installer: unknown option {other}"));
    }
    if !cfg!(windows) {
        return Err("cargo xtask installer makes the Windows setup from Windows programs: run it on Windows. Here, cargo xtask release builds the programs for this system.".into());
    }
    let makensis = find_makensis().ok_or(NO_MAKENSIS)?;
    let sign_with = signing()?;
    let root = workspace_root()?;
    let out = root.join("dist");
    let p = if skip_release {
        let p = plan(&root, &out)?;
        if !p.folder.join("version.json").is_file() {
            return Err(format!(
                "{} has no release: run cargo xtask installer without --skip-release",
                p.folder.display()
            ));
        }
        p
    } else {
        run_release(&root, &out, false)?
    };
    if let Some(s) = &sign_with {
        for name in ["moneykeep-app", "moneykeep-server", "moneykeep", "keep-mcp"] {
            sign(s, &p.folder.join(exe(name)))?;
        }
    }
    installer_inputs(&root, &p.folder)?;
    let setup = out.join(setup_name(&p.version));
    println!("==> makensis installer/moneykeep.nsi");
    let status = Command::new(&makensis)
        .args(makensis_args(
            &p.version,
            &p.folder,
            &setup,
            &root.join("installer").join("moneykeep.nsi"),
        ))
        .current_dir(&root)
        .status()
        .map_err(|e| format!("cannot run makensis: {e}"))?;
    if !status.success() || !setup.is_file() {
        return Err("makensis failed".into());
    }
    match &sign_with {
        Some(s) => sign(s, &setup)?,
        None => println!("Not signed: Windows SmartScreen will warn on other computers."),
    }
    println!("\nxtask installer: {}", setup.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;

    /// RP1: the dry run lists the steps and files and writes version.json, whose
    /// capture version is the one built into the server and the desktop (both take
    /// it from mk-capture-api).
    #[test]
    fn rp1_release_dry_run_writes_version_json() {
        let out = tempfile::tempdir().unwrap();
        let root = workspace_root().unwrap();
        let p = run_release(&root, out.path(), true).unwrap();
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(p.folder.join("version.json")).unwrap()).unwrap();
        assert_eq!(v["capture_version"], mk_capture_api::CAPTURE_VERSION);
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert!(v["built"].as_str().unwrap().ends_with('Z'));
        assert!(v.get("commit").is_some());
        assert_eq!(
            p.folder,
            out.path()
                .join(format!("MoneyKeep-{}", env!("CARGO_PKG_VERSION")))
        );
        let names: Vec<&str> = p.files.iter().map(|(_, n)| n.as_str()).collect();
        for name in ["moneykeep-app", "moneykeep-server", "moneykeep", "keep-mcp"] {
            assert!(names.contains(&exe(name).as_str()), "{name}");
        }
        for d in DOCUMENTS {
            assert!(names.contains(&d), "{d}");
        }
        assert!(p.steps.iter().any(|s| s.contains("trunk build --release")));
        // Nothing but version.json was made.
        let made: Vec<_> = std::fs::read_dir(&p.folder).unwrap().flatten().collect();
        assert_eq!(made.len(), 1);
    }

    #[test]
    fn dates_and_versions() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_794_052_800), "2026-11-07T12:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(version_quad("0.0.1"), "0.0.1.0");
        assert_eq!(version_quad("1.2.3-beta.1"), "1.2.3.0");
        assert_eq!(version_quad("1.2"), "1.2.0.0");
        assert_eq!(setup_name("0.9.3"), "MoneyKeep-Setup-0.9.3.exe");
    }

    /// RP6: makensis compiles installer/moneykeep.nsi (with placeholder programs and
    /// the real icon and licence text); skipped with a note without makensis.
    #[test]
    fn rp6_installer_script_compiles() {
        let Some(makensis) = find_makensis() else {
            println!(
                "SKIPPED: makensis (NSIS) is not installed; installer/moneykeep.nsi was not compiled"
            );
            return;
        };
        let root = workspace_root().unwrap();
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("MoneyKeep-0.0.1");
        std::fs::create_dir_all(&src).unwrap();
        // The script names the Windows programs, whatever this system is.
        for name in ["moneykeep-app", "moneykeep-server", "moneykeep", "keep-mcp"] {
            std::fs::write(src.join(format!("{name}.exe")), b"placeholder").unwrap();
        }
        for doc in DOCUMENTS {
            std::fs::copy(root.join(doc), src.join(doc)).unwrap();
        }
        std::fs::write(src.join("version.json"), b"{}").unwrap();
        std::fs::write(src.join("licence.txt"), licence_text(&root).unwrap()).unwrap();
        std::fs::write(src.join("moneykeep.ico"), mk_ui::app_icon_ico()).unwrap();
        let setup = d.path().join(setup_name("0.0.1"));
        let out = Command::new(&makensis)
            .args(makensis_args(
                "0.0.1",
                &src,
                &setup,
                &root.join("installer").join("moneykeep.nsi"),
            ))
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "makensis failed:\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let bytes = std::fs::read(&setup).unwrap();
        assert_eq!(bytes.get(..2), Some(&b"MZ"[..]), "a Windows program");
        // No warnings: they usually mean a mistake (an unused function, a page
        // macro in the wrong place).
        let log = String::from_utf8_lossy(&out.stdout).to_lowercase();
        assert!(
            !log.contains("warning:"),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    #[test]
    fn licence_page_has_windows_line_ends() {
        let t = licence_text(&workspace_root().unwrap()).unwrap();
        assert!(t.contains("MIT license"));
        assert!(!t.replace("\r\n", "").contains('\n'));
    }
}
