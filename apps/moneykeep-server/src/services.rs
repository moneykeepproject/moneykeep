//! The capture server and `cloudflared` as background services (mobile-capture.md
//! revision 2, section B5).
//!
//! The desktop runs `moneykeep-server services apply --plan FILE --report FILE`,
//! elevated once on Windows (UAC), and this module carries the plan out:
//!
//! - the capture server as a service that starts with the computer (a Windows
//!   service, a systemd user unit on Linux, a launchd agent on macOS);
//! - for a new tunnel, `cloudflared service install <token>` (Cloudflare's
//!   "Create a tunnel (API)" page,
//!   <https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/get-started/create-remote-tunnel-api/>),
//!   using an installed `cloudflared`, or on Windows the official installer from
//!   Cloudflare's GitHub releases (download links on
//!   <https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/downloads/>),
//!   refused unless its Authenticode signature is valid and issued to Cloudflare;
//! - an existing `cloudflared` service running a different tunnel is never replaced.
//!
//! Everything that touches the operating system sits behind [`ServiceManager`],
//! [`SignatureChecker`] and [`Downloader`], so the rules are tested with fakes. The
//! real Windows code is compiled only on Windows (`cfg(windows)`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The server's service name (Windows service, systemd unit stem).
pub const SERVER_SERVICE: &str = "MoneyKeepCapture";
/// The official Windows installer (64-bit).
pub const CLOUDFLARED_MSI_URL: &str = "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.msi";
/// Hosts the installer download may visit (GitHub redirects release downloads to
/// its asset hosts).
pub const DOWNLOAD_HOSTS: [&str; 3] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
/// The signer the installer must carry.
pub const CLOUDFLARE_SIGNER: &str = "Cloudflare, Inc.";
const MAX_INSTALLER: usize = 200 * 1024 * 1024;

/// A service's state (same names as the desktop's `ServiceState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    NotInstalled,
    Stopped,
    Running,
}

/// `services status`: what the desktop's setup dialog needs to know (same shape as
/// the desktop's `HostReport`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub os: String,
    pub server_program: bool,
    pub server: State,
    pub cloudflared_installed: bool,
    pub cloudflared_service: Option<State>,
    pub can_download_cloudflared: bool,
    pub lan_addresses: Vec<String>,
    pub notes: Vec<String>,
    /// This program's build version (revision 4: Update server compares it).
    #[serde(default)]
    pub program_version: String,
    /// This program has the phone app built in.
    #[serde(default)]
    pub program_has_app: bool,
    /// The program the server's service runs, when installed.
    #[serde(default)]
    pub server_path: Option<String>,
}

/// The operating system's service control.
pub trait ServiceManager {
    fn server_state(&self) -> State;
    /// Create (or update) the server's service with this command line and start it.
    fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String>;
    fn uninstall_server(&self) -> Result<(), String>;
    fn start_server(&self) -> Result<(), String>;
    /// Stop the server's service and wait until its process has ended, ending it
    /// after `wait` (revision 4: the program file must be free to replace).
    fn stop_server(&self, wait: std::time::Duration) -> Result<(), String>;
    /// The program file the server's service runs, when installed.
    fn server_path(&self) -> Option<PathBuf>;
    /// An installed `cloudflared` program.
    fn cloudflared_path(&self) -> Option<PathBuf>;
    /// The `cloudflared` service, if one exists: its state and command line (which
    /// holds the tunnel token it runs).
    fn cloudflared_service(&self) -> Option<(State, String)>;
    /// Run the downloaded installer (Windows).
    fn install_cloudflared_package(&self, installer: &Path) -> Result<(), String>;
    /// `cloudflared service install <token>`.
    fn install_cloudflared_service(&self, exe: &Path, token: &str) -> Result<(), String>;
    /// `cloudflared service uninstall`.
    fn uninstall_cloudflared_service(&self, exe: &Path) -> Result<(), String>;
}

/// Checks a downloaded file's code signature; `Ok` carries the signer's subject.
pub trait SignatureChecker {
    fn signer(&self, file: &Path) -> Result<String, String>;
}

/// Downloads over HTTPS.
pub trait Downloader {
    fn download(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String>;
}

/// Whether the server in `data_dir` answers its health check (waiting a little
/// for it to start).
pub trait Probe {
    fn healthy(&self, data_dir: &Path) -> bool;
}

/// What `apply` works with: the operating system's pieces (fakes in tests) and the
/// install folder.
pub struct Env<'a> {
    pub sm: &'a dyn ServiceManager,
    pub sig: &'a dyn SignatureChecker,
    pub dl: &'a dyn Downloader,
    pub probe: &'a dyn Probe,
    pub can_download: bool,
    pub tmp: &'a Path,
    /// Where the server program is installed (the service runs it from here).
    pub install_dir: &'a Path,
}

impl std::fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Env")
            .field("install_dir", &self.install_dir)
            .finish_non_exhaustive()
    }
}

/// The server program's file name.
pub fn program_name() -> &'static str {
    if cfg!(windows) {
        "moneykeep-server.exe"
    } else {
        "moneykeep-server"
    }
}

/// The install folder (revision 4): `%ProgramFiles%\MoneyKeep\capture` on Windows,
/// `~/.local/share/moneykeep/capture` on Linux, `~/Library/Application
/// Support/MoneyKeep/capture` on macOS.
pub fn install_dir() -> PathBuf {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    if cfg!(windows) {
        std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Program Files"))
            .join("MoneyKeep")
            .join("capture")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/MoneyKeep/capture")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join("moneykeep")
            .join("capture")
    }
}

/// What to do (written by the desktop, read once and deleted).
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Plan {
    pub data_dir: PathBuf,
    /// Install (or update) the server's service.
    #[serde(default)]
    pub install_server: bool,
    /// Let the server listen on a LAN address (`--allow-lan`).
    #[serde(default)]
    pub allow_lan: bool,
    /// Install `cloudflared` as a service with this tunnel token.
    #[serde(default)]
    pub tunnel_token: Option<String>,
    #[serde(default)]
    pub remove_server: bool,
    #[serde(default)]
    pub remove_cloudflared: bool,
    #[serde(default)]
    pub start_server: bool,
    /// Replace the installed server program with this one and restart it
    /// (revision 4, Update server).
    #[serde(default)]
    pub update_server: bool,
}

impl std::fmt::Debug for Plan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plan")
            .field("data_dir", &self.data_dir)
            .field("install_server", &self.install_server)
            .field(
                "tunnel_token",
                &self.tunnel_token.as_ref().map(|_| "(hidden)"),
            )
            .finish_non_exhaustive()
    }
}

/// What was done (never a token).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub ok: bool,
    pub actions: Vec<String>,
    /// `cloudflared` was installed as a service by this run.
    pub cloudflared_service: bool,
    pub error: Option<String>,
}

/// The server's service command line.
pub fn server_args(data_dir: &Path, allow_lan: bool) -> Vec<String> {
    let mut args = vec![
        if cfg!(windows) { "service-run" } else { "run" }.to_owned(),
        "--data".to_owned(),
        data_dir.display().to_string(),
        "--key-file".to_owned(),
    ];
    if allow_lan {
        args.push("--allow-lan".to_owned());
    }
    args
}

/// Carry out a plan. Stops at the first failure.
pub fn apply(plan: &Plan, exe: &Path, env: &Env<'_>) -> Report {
    let mut report = Report::default();
    match apply_inner(plan, exe, env, &mut report) {
        Ok(()) => report.ok = true,
        Err(e) => report.error = Some(e),
    }
    report
}

/// Copy `exe` into the install folder (unless it already runs from there); returns
/// the installed path.
fn install_copy(exe: &Path, dir: &Path) -> Result<PathBuf, String> {
    let target = dir.join(program_name());
    if same_file(exe, &target) {
        return Ok(target);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    std::fs::copy(exe, &target).map_err(|e| {
        format!(
            "cannot copy the server program to {}: {e}",
            target.display()
        )
    })?;
    Ok(target)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Update server (revision 4): stop the service and wait for its process, keep the
/// installed program as `.old`, copy the new one in, register the service with the
/// install-folder path, start it and check its health; on failure put the old
/// program back and start it.
fn update(plan: &Plan, exe: &Path, env: &Env<'_>, report: &mut Report) -> Result<(), String> {
    let sm = env.sm;
    let target = env.install_dir.join(program_name());
    let old = env.install_dir.join(format!("{}.old", program_name()));
    let args = server_args(&plan.data_dir, plan.allow_lan);
    if sm.server_state() != State::NotInstalled {
        sm.stop_server(std::time::Duration::from_secs(30))?;
        report.actions.push("capture server stopped".into());
    }
    std::fs::create_dir_all(env.install_dir)
        .map_err(|e| format!("cannot create {}: {e}", env.install_dir.display()))?;
    let had_old = target.is_file();
    if had_old {
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&target, &old)
            .map_err(|e| format!("cannot set the old server program aside: {e}"))?;
    }
    let restore = |why: String| -> Result<(), String> {
        let _ = sm.stop_server(std::time::Duration::from_secs(30));
        if had_old {
            let _ = std::fs::remove_file(&target);
            let _ = std::fs::rename(&old, &target);
            let _ = sm.install_server(&target, &args);
        }
        Err(format!("{why} The previous server program was restored."))
    };
    if let Err(e) = std::fs::copy(exe, &target) {
        return restore(format!("The new server program could not be copied: {e}."));
    }
    let moved = sm.server_path().is_some_and(|p| !same_file(&p, &target));
    if let Err(e) = sm.install_server(&target, &args) {
        return restore(format!("The new server could not be started: {e}."));
    }
    if !env.probe.healthy(&plan.data_dir) {
        return restore("The new server did not answer its health check.".into());
    }
    let _ = std::fs::remove_file(&old);
    if moved {
        report
            .actions
            .push(format!("the service now runs {}", target.display()));
    }
    report
        .actions
        .push("capture server updated and running".into());
    Ok(())
}

fn apply_inner(plan: &Plan, exe: &Path, env: &Env<'_>, report: &mut Report) -> Result<(), String> {
    let (sm, sig, dl, can_download, tmp) = (env.sm, env.sig, env.dl, env.can_download, env.tmp);
    if plan.update_server {
        update(plan, exe, env, report)?;
    }
    if plan.remove_cloudflared {
        if let Some(cf) = sm.cloudflared_path() {
            sm.uninstall_cloudflared_service(&cf)?;
            report.actions.push("cloudflared service removed".into());
        }
    }
    if plan.remove_server && sm.server_state() != State::NotInstalled {
        sm.uninstall_server()?;
        report.actions.push("capture server service removed".into());
    }
    if plan.install_server {
        // The service runs its own copy in the install folder, never the build
        // folder (revision 4), so rebuilding never touches the running program.
        if sm.server_state() != State::NotInstalled {
            sm.stop_server(std::time::Duration::from_secs(30))?;
        }
        let installed = install_copy(exe, env.install_dir)?;
        sm.install_server(&installed, &server_args(&plan.data_dir, plan.allow_lan))?;
        report
            .actions
            .push("capture server installed as a service that starts with the computer".into());
    }
    if let Some(token) = &plan.tunnel_token {
        if let Some((_, command_line)) = sm.cloudflared_service() {
            if command_line.contains(token.as_str()) {
                report
                    .actions
                    .push("cloudflared already runs this tunnel".into());
                return start_if(plan, sm, report);
            }
            return Err(
                "A cloudflared service for another tunnel is already installed on this computer; it was not replaced. Choose \"Add to my existing tunnel\" in MoneyKeep."
                    .into(),
            );
        }
        let cf = match sm.cloudflared_path() {
            Some(p) => p,
            None if can_download => {
                download_installer(sm, sig, dl, tmp)?;
                report.actions.push(format!(
                    "cloudflared downloaded from Cloudflare's GitHub releases (signed by {CLOUDFLARE_SIGNER}) and installed"
                ));
                sm.cloudflared_path().ok_or_else(|| {
                    "cloudflared was installed but could not be found afterwards".to_owned()
                })?
            }
            None => {
                return Err(
                    "cloudflared is not installed: install it (https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/downloads/) and try again."
                        .into(),
                );
            }
        };
        sm.install_cloudflared_service(&cf, token)?;
        report.cloudflared_service = true;
        report
            .actions
            .push("cloudflared installed as a service for the tunnel".into());
    }
    start_if(plan, sm, report)
}

fn start_if(plan: &Plan, sm: &dyn ServiceManager, report: &mut Report) -> Result<(), String> {
    if plan.start_server {
        sm.start_server()?;
        report.actions.push("capture server started".into());
    }
    Ok(())
}

/// Download the official installer, check its signature, run it. The file is
/// deleted whatever happens.
fn download_installer(
    sm: &dyn ServiceManager,
    sig: &dyn SignatureChecker,
    dl: &dyn Downloader,
    tmp: &Path,
) -> Result<(), String> {
    let bytes = dl.download(CLOUDFLARED_MSI_URL, MAX_INSTALLER)?;
    let file = tmp.join("cloudflared-windows-amd64.msi");
    std::fs::write(&file, &bytes).map_err(|e| format!("cannot save the installer: {e}"))?;
    let result = (|| {
        let signer = sig.signer(&file).map_err(|e| {
            format!("The downloaded cloudflared installer was refused: its signature is not valid ({e}).")
        })?;
        if !signer.contains(CLOUDFLARE_SIGNER) {
            return Err(format!(
                "The downloaded cloudflared installer was refused: it is signed by {signer}, not {CLOUDFLARE_SIGNER}."
            ));
        }
        sm.install_cloudflared_package(&file)
    })();
    let _ = std::fs::remove_file(&file);
    result
}

/// This computer's private IPv4 address used for outgoing traffic (no packet is
/// sent: connecting a UDP socket only picks the route).
pub fn lan_addresses() -> Vec<String> {
    let probe = || -> Option<std::net::IpAddr> {
        let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect("192.0.2.1:9").ok()?;
        s.local_addr().ok().map(|a| a.ip())
    };
    match probe() {
        Some(std::net::IpAddr::V4(ip)) if ip.is_private() => vec![ip.to_string()],
        _ => Vec::new(),
    }
}

/// `services status` with these service controls.
pub fn status(sm: &dyn ServiceManager) -> Status {
    Status {
        program_version: crate::VERSION.to_owned(),
        program_has_app: crate::PhoneApp::embedded().is_some(),
        server_path: sm.server_path().map(|p| p.display().to_string()),
        os: std::env::consts::OS.to_owned(),
        server_program: true,
        server: sm.server_state(),
        cloudflared_installed: sm.cloudflared_path().is_some(),
        cloudflared_service: sm.cloudflared_service().map(|s| s.0),
        can_download_cloudflared: cfg!(windows),
        lan_addresses: lan_addresses(),
        notes: Vec::new(),
    }
}

/// The program of a service command line: the quoted first part, or up to the
/// first space.
pub fn program_of(command_line: &str) -> Option<PathBuf> {
    let c = command_line.trim();
    let p = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => c.split(' ').next()?,
    };
    (!p.is_empty()).then(|| PathBuf::from(p))
}

/// Run a program and wait; `Err` with its output when it fails.
pub fn run(program: &Path, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!(
            "{} failed: {}",
            program.file_name().map_or_else(
                || program.display().to_string(),
                |n| n.to_string_lossy().into_owned()
            ),
            err.trim().chars().take(400).collect::<String>()
        ))
    }
}

/// A program on `PATH` or in one of `extra` folders.
pub fn find_program(name: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .chain(extra.iter().cloned())
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
}

/// The health check over plain HTTP to the address in `server.toml`, retried for
/// up to 20 seconds while the server starts.
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpProbe;

impl Probe for HttpProbe {
    fn healthy(&self, data_dir: &Path) -> bool {
        let Ok(text) = std::fs::read_to_string(data_dir.join(crate::config::CONFIG_FILE)) else {
            return false;
        };
        let Ok(config) = crate::Config::parse(&text) else {
            return false;
        };
        let url = format!("http://{}{}", config.listen, mc_capture_api::HEALTH_PATH);
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(3)))
            .build()
            .new_agent();
        for _ in 0..40 {
            if agent
                .get(&url)
                .call()
                .is_ok_and(|r| r.status().as_u16() == 200)
            {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        false
    }
}

/// HTTPS downloads restricted to [`DOWNLOAD_HOSTS`], following at most five
/// redirects, with the operating system's trusted roots.
#[derive(Debug, Clone, Copy, Default)]
pub struct HttpsDownloader;

impl Downloader for HttpsDownloader {
    fn download(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        use std::io::Read;
        use std::sync::Arc;
        let roots: Vec<ureq::tls::Certificate<'static>> = rustls_native_certs::load_native_certs()
            .certs
            .into_iter()
            .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
            .collect();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::Specific(Arc::new(roots)))
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(600)))
            .build()
            .new_agent();
        let mut next = url.to_owned();
        for _ in 0..=5 {
            let host = next
                .strip_prefix("https://")
                .and_then(|r| r.split(['/', '?', '#']).next())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !DOWNLOAD_HOSTS.contains(&host.as_str()) {
                return Err(format!(
                    "the download went to {host:?}, which is not allowed"
                ));
            }
            let mut resp = agent.get(&next).call().map_err(|e| e.to_string())?;
            let status = resp.status().as_u16();
            if (300..400).contains(&status) {
                next = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
                    .ok_or("a redirect without a target")?;
                continue;
            }
            if status != 200 {
                return Err(format!("the download answered HTTP {status}"));
            }
            let limit = u64::try_from(max_bytes).unwrap_or(u64::MAX);
            let mut body = Vec::new();
            resp.body_mut()
                .with_config()
                .limit(limit)
                .reader()
                .take(limit)
                .read_to_end(&mut body)
                .map_err(|e| e.to_string())?;
            return Ok(body);
        }
        Err("too many redirects".into())
    }
}

// ----- the operating systems --------------------------------------------------------------

/// The real service controls of this operating system.
pub fn system() -> Box<dyn ServiceManager> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsServices)
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::SystemdUser)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::Launchd)
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Box::new(Unsupported)
    }
}

/// The real signature check: Authenticode on Windows; elsewhere nothing is
/// downloaded, so every file is refused.
pub fn signature_checker() -> Box<dyn SignatureChecker> {
    #[cfg(windows)]
    {
        Box::new(windows::Authenticode)
    }
    #[cfg(not(windows))]
    {
        Box::new(NoSignatures)
    }
}

/// Refuses every file (downloads happen on Windows only).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSignatures;

impl SignatureChecker for NoSignatures {
    fn signer(&self, _: &Path) -> Result<String, String> {
        Err("code signatures are checked on Windows only".into())
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
#[derive(Debug, Clone, Copy)]
struct Unsupported;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
impl ServiceManager for Unsupported {
    fn server_state(&self) -> State {
        State::NotInstalled
    }
    fn install_server(&self, _: &Path, _: &[String]) -> Result<(), String> {
        Err("services are not supported on this system; run moneykeep-server run yourself".into())
    }
    fn uninstall_server(&self) -> Result<(), String> {
        Ok(())
    }
    fn start_server(&self) -> Result<(), String> {
        Err("services are not supported on this system".into())
    }
    fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
        Ok(())
    }
    fn server_path(&self) -> Option<PathBuf> {
        None
    }
    fn cloudflared_path(&self) -> Option<PathBuf> {
        find_program("cloudflared", &[])
    }
    fn cloudflared_service(&self) -> Option<(State, String)> {
        None
    }
    fn install_cloudflared_package(&self, _: &Path) -> Result<(), String> {
        Err("not supported".into())
    }
    fn install_cloudflared_service(&self, _: &Path, _: &str) -> Result<(), String> {
        Err("not supported".into())
    }
    fn uninstall_cloudflared_service(&self, _: &Path) -> Result<(), String> {
        Err("not supported".into())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    //! A systemd user unit (starts at login; at boot once lingering is enabled) and
    //! the `cloudflared` system service installed through `pkexec`.

    use super::*;

    const UNIT: &str = "moneykeep-capture.service";

    fn unit_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("systemd/user").join(UNIT))
    }

    fn systemctl(args: &[&str]) -> Result<String, String> {
        run(Path::new("systemctl"), args)
    }

    fn quote(s: &str) -> String {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }

    #[derive(Debug, Clone, Copy)]
    pub struct SystemdUser;

    impl ServiceManager for SystemdUser {
        fn server_state(&self) -> State {
            match systemctl(&["--user", "is-active", UNIT]) {
                Ok(s) if s.trim() == "active" => State::Running,
                _ if unit_path().is_some_and(|p| p.is_file()) => State::Stopped,
                _ => State::NotInstalled,
            }
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            let path = unit_path().ok_or("HOME is not set")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let cmd: Vec<String> = std::iter::once(exe.display().to_string())
                .chain(args.iter().cloned())
                .map(|a| quote(&a))
                .collect();
            let unit = format!(
                "[Unit]\nDescription=MoneyKeep phone capture server\nAfter=network-online.target\n\n\
                 [Service]\nExecStart={}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
                cmd.join(" ")
            );
            std::fs::write(&path, unit).map_err(|e| e.to_string())?;
            systemctl(&["--user", "daemon-reload"])?;
            systemctl(&["--user", "enable", UNIT])?;
            systemctl(&["--user", "restart", UNIT])?;
            // Start at boot rather than at login (allowed for the user by default on
            // most systems; harmless when refused).
            let _ = run(Path::new("loginctl"), &["enable-linger"]);
            Ok(())
        }
        fn uninstall_server(&self) -> Result<(), String> {
            let _ = systemctl(&["--user", "disable", "--now", UNIT]);
            if let Some(p) = unit_path() {
                let _ = std::fs::remove_file(p);
            }
            systemctl(&["--user", "daemon-reload"]).map(|_| ())
        }
        fn start_server(&self) -> Result<(), String> {
            systemctl(&["--user", "start", UNIT]).map(|_| ())
        }
        fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
            // `systemctl stop` waits for the process (and ends it after systemd's
            // own stop timeout).
            if self.server_state() == State::Running {
                systemctl(&["--user", "stop", UNIT])?;
            }
            Ok(())
        }
        fn server_path(&self) -> Option<PathBuf> {
            let unit = std::fs::read_to_string(unit_path()?).ok()?;
            let line = unit.lines().find_map(|l| l.strip_prefix("ExecStart="))?;
            program_of(line)
        }
        fn cloudflared_path(&self) -> Option<PathBuf> {
            find_program(
                "cloudflared",
                &[PathBuf::from("/usr/local/bin"), PathBuf::from("/usr/bin")],
            )
        }
        fn cloudflared_service(&self) -> Option<(State, String)> {
            let unit = std::fs::read_to_string("/etc/systemd/system/cloudflared.service").ok()?;
            let state = match systemctl(&["is-active", "cloudflared.service"]) {
                Ok(s) if s.trim() == "active" => State::Running,
                _ => State::Stopped,
            };
            Some((state, unit))
        }
        fn install_cloudflared_package(&self, _: &Path) -> Result<(), String> {
            Err("cloudflared is not downloaded on Linux; install it from Cloudflare's package repository".into())
        }
        fn install_cloudflared_service(&self, exe: &Path, token: &str) -> Result<(), String> {
            let exe = exe.display().to_string();
            run(Path::new("pkexec"), &[&exe, "service", "install", token]).map(|_| ())
        }
        fn uninstall_cloudflared_service(&self, exe: &Path) -> Result<(), String> {
            let exe = exe.display().to_string();
            run(Path::new("pkexec"), &[&exe, "service", "uninstall"]).map(|_| ())
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    //! A launchd agent for the server; `cloudflared service install` with
    //! administrator rights through `osascript`.

    use super::*;

    const LABEL: &str = "com.moneykeep.capture-server";
    const CF_PLIST: &str = "/Library/LaunchDaemons/com.cloudflare.cloudflared.plist";

    fn plist_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist"))
        })
    }

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn admin(command: &str) -> Result<(), String> {
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            command.replace('\\', "\\\\").replace('"', "\\\"")
        );
        run(Path::new("osascript"), &["-e", &script]).map(|_| ())
    }

    fn sh_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "'\\''"))
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Launchd;

    impl ServiceManager for Launchd {
        fn server_state(&self) -> State {
            match run(Path::new("launchctl"), &["list", LABEL]) {
                Ok(out) if out.contains("\"PID\"") => State::Running,
                Ok(_) => State::Stopped,
                Err(_) if plist_path().is_some_and(|p| p.is_file()) => State::Stopped,
                Err(_) => State::NotInstalled,
            }
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            let path = plist_path().ok_or("HOME is not set")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let items: String = std::iter::once(exe.display().to_string())
                .chain(args.iter().cloned())
                .map(|a| format!("    <string>{}</string>\n", xml(&a)))
                .collect();
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  <array>\n{items}  </array>\n\
                 <key>RunAtLoad</key><true/>\n  <key>KeepAlive</key><true/>\n</dict>\n</plist>\n"
            );
            std::fs::write(&path, plist).map_err(|e| e.to_string())?;
            let p = path.display().to_string();
            let _ = run(Path::new("launchctl"), &["unload", &p]);
            run(Path::new("launchctl"), &["load", "-w", &p]).map(|_| ())
        }
        fn uninstall_server(&self) -> Result<(), String> {
            if let Some(path) = plist_path() {
                let p = path.display().to_string();
                let _ = run(Path::new("launchctl"), &["unload", "-w", &p]);
                let _ = std::fs::remove_file(path);
            }
            Ok(())
        }
        fn start_server(&self) -> Result<(), String> {
            run(Path::new("launchctl"), &["start", LABEL]).map(|_| ())
        }
        fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
            // Unloading stops it (KeepAlive would restart a plain stop).
            if let Some(path) = plist_path().filter(|p| p.is_file()) {
                let p = path.display().to_string();
                let _ = run(Path::new("launchctl"), &["unload", &p]);
            }
            Ok(())
        }
        fn server_path(&self) -> Option<PathBuf> {
            let text = std::fs::read_to_string(plist_path()?).ok()?;
            let after = text.split("<key>ProgramArguments</key>").nth(1)?;
            let first = after.split("<string>").nth(1)?.split("</string>").next()?;
            Some(PathBuf::from(
                first
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&"),
            ))
        }
        fn cloudflared_path(&self) -> Option<PathBuf> {
            find_program(
                "cloudflared",
                &[
                    PathBuf::from("/opt/homebrew/bin"),
                    PathBuf::from("/usr/local/bin"),
                ],
            )
        }
        fn cloudflared_service(&self) -> Option<(State, String)> {
            std::fs::read_to_string(CF_PLIST)
                .ok()
                .map(|text| (State::Running, text))
        }
        fn install_cloudflared_package(&self, _: &Path) -> Result<(), String> {
            Err("cloudflared is not downloaded on macOS; install it with Homebrew (brew install cloudflared)".into())
        }
        fn install_cloudflared_service(&self, exe: &Path, token: &str) -> Result<(), String> {
            admin(&format!(
                "{} service install {}",
                sh_quote(&exe.display().to_string()),
                sh_quote(token)
            ))
        }
        fn uninstall_cloudflared_service(&self, exe: &Path) -> Result<(), String> {
            admin(&format!(
                "{} service uninstall",
                sh_quote(&exe.display().to_string())
            ))
        }
    }
}

#[cfg(windows)]
pub mod windows {
    //! Windows: the server as a Windows service (the `windows-service` crate, whose
    //! API wraps the Service Control Manager), `cloudflared` through its own
    //! `service install`, and the installer's Authenticode signature checked by
    //! Windows through PowerShell's `Get-AuthenticodeSignature` (no unsafe code: the
    //! workspace forbids it). This module is compiled only on Windows and was not
    //! built in the Linux environment the rest was tested in.

    use std::ffi::OsString;
    use std::os::windows::process::CommandExt;
    use std::sync::OnceLock;
    use std::sync::mpsc;
    use std::time::Duration;

    use windows_service::service::{
        ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl, ServiceExitCode,
        ServiceInfo, ServiceStartType, ServiceState, ServiceStatus, ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
    use windows_service::service_manager::{ServiceManager as Scm, ServiceManagerAccess};
    use windows_service::{define_windows_service, service_dispatcher};

    use super::*;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CLOUDFLARED_SERVICE: &str = "Cloudflared";

    fn err(e: windows_service::Error) -> String {
        e.to_string()
    }

    fn state_of(name: &str) -> Option<(State, String)> {
        let scm = Scm::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).ok()?;
        let svc = scm
            .open_service(
                name,
                ServiceAccess::QUERY_STATUS | ServiceAccess::QUERY_CONFIG,
            )
            .ok()?;
        let state = match svc.query_status().ok()?.current_state {
            ServiceState::Running | ServiceState::StartPending => State::Running,
            _ => State::Stopped,
        };
        let command = svc
            .query_config()
            .map(|c| c.executable_path.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some((state, command))
    }

    fn quiet(program: &Path, args: &[&str]) -> Result<(), String> {
        let out = std::process::Command::new(program)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{} failed: {}",
                program.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    #[derive(Debug, Clone, Copy)]
    pub struct WindowsServices;

    impl super::ServiceManager for WindowsServices {
        fn server_state(&self) -> State {
            state_of(SERVER_SERVICE).map_or(State::NotInstalled, |s| s.0)
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            let scm = Scm::local_computer(
                None::<&str>,
                ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
            )
            .map_err(err)?;
            let info = ServiceInfo {
                name: OsString::from(SERVER_SERVICE),
                display_name: OsString::from("MoneyKeep phone capture server"),
                service_type: ServiceType::OWN_PROCESS,
                start_type: ServiceStartType::AutoStart,
                error_control: ServiceErrorControl::Normal,
                executable_path: exe.to_path_buf(),
                launch_arguments: args.iter().map(OsString::from).collect(),
                dependencies: Vec::new(),
                account_name: None,
                account_password: None,
            };
            let access = ServiceAccess::QUERY_STATUS
                | ServiceAccess::START
                | ServiceAccess::STOP
                | ServiceAccess::CHANGE_CONFIG;
            let svc = match scm.open_service(SERVER_SERVICE, access) {
                Ok(svc) => {
                    let _ = svc.stop();
                    std::thread::sleep(Duration::from_secs(2));
                    svc.change_config(&info).map_err(err)?;
                    svc
                }
                Err(_) => scm.create_service(&info, access).map_err(err)?,
            };
            let _ = svc.set_description(
                "Keeps receipts and expenses sent from your phone until MoneyKeep collects them.",
            );
            svc.start::<&str>(&[]).map_err(err)
        }
        fn uninstall_server(&self) -> Result<(), String> {
            let scm =
                Scm::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(err)?;
            let svc = scm
                .open_service(SERVER_SERVICE, ServiceAccess::STOP | ServiceAccess::DELETE)
                .map_err(err)?;
            let _ = svc.stop();
            svc.delete().map_err(err)
        }
        fn start_server(&self) -> Result<(), String> {
            let scm =
                Scm::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(err)?;
            let svc = scm
                .open_service(SERVER_SERVICE, ServiceAccess::START)
                .map_err(err)?;
            svc.start::<&str>(&[]).map_err(err)
        }
        fn cloudflared_path(&self) -> Option<PathBuf> {
            let extra: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles"]
                .iter()
                .filter_map(|v| std::env::var_os(v))
                .map(|p| PathBuf::from(p).join("cloudflared"))
                .collect();
            find_program("cloudflared", &extra)
        }
        fn cloudflared_service(&self) -> Option<(State, String)> {
            state_of(CLOUDFLARED_SERVICE)
        }
        fn install_cloudflared_package(&self, installer: &Path) -> Result<(), String> {
            let file = installer.display().to_string();
            quiet(Path::new("msiexec"), &["/i", &file, "/quiet", "/norestart"])
        }
        fn install_cloudflared_service(&self, exe: &Path, token: &str) -> Result<(), String> {
            quiet(exe, &["service", "install", token])
        }
        fn uninstall_cloudflared_service(&self, exe: &Path) -> Result<(), String> {
            quiet(exe, &["service", "uninstall"])
        }
    }

    /// Authenticode through Windows (`Get-AuthenticodeSignature`): `Ok` with the
    /// signer's subject only when the status is `Valid`.
    #[derive(Debug, Clone, Copy)]
    pub struct Authenticode;

    impl SignatureChecker for Authenticode {
        fn signer(&self, file: &Path) -> Result<String, String> {
            let path = file.display().to_string().replace('\'', "''");
            let script = format!(
                "$s = Get-AuthenticodeSignature -LiteralPath '{path}'; \
                 if ($s.Status -ne 'Valid') {{ Write-Output $s.Status; exit 2 }}; \
                 Write-Output $s.SignerCertificate.Subject"
            );
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|e| format!("cannot run PowerShell: {e}"))?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if out.status.success() {
                Ok(text)
            } else {
                Err(format!("signature status {text}"))
            }
        }
    }

    // ----- running as a service ----------------------------------------------------------

    static ARGS: OnceLock<(PathBuf, bool)> = OnceLock::new();

    define_windows_service!(ffi_service_main, service_main);

    /// `service-run`: hand control to the Service Control Manager.
    pub fn run_service(data: PathBuf, allow_lan: bool) -> Result<(), String> {
        let _ = ARGS.set((data, allow_lan));
        service_dispatcher::start(SERVER_SERVICE, ffi_service_main).map_err(err)
    }

    fn service_main(_: Vec<OsString>) {
        let _ = serve();
    }

    fn serve() -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        let handler = move |event| match event {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                let _ = tx.send(());
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        };
        let handle = service_control_handler::register(SERVER_SERVICE, handler).map_err(err)?;
        let status = |state: ServiceState, accept: ServiceControlAccept, code: u32| ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: ServiceExitCode::Win32(code),
            checkpoint: 0,
            wait_hint: Duration::default(),
            process_id: None,
        };
        let (data, allow_lan) = ARGS.get().cloned().ok_or("no service arguments")?;
        let started = crate::Options::for_dir(&data, allow_lan).and_then(|mut o| {
            o.key_home = crate::KeyHome::File;
            o.log = crate::file_log(&data.join("server.log"));
            crate::start(o)
        });
        match started {
            Ok(running) => {
                let _ = handle.set_service_status(status(
                    ServiceState::Running,
                    ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
                    0,
                ));
                let _ = rx.recv();
                drop(running);
                let _ = handle.set_service_status(status(
                    ServiceState::Stopped,
                    ServiceControlAccept::empty(),
                    0,
                ));
            }
            Err(e) => {
                let log = crate::file_log(&data.join("server.log"));
                log(&format!("could not start: {e}"));
                let _ = handle.set_service_status(status(
                    ServiceState::Stopped,
                    ServiceControlAccept::empty(),
                    1,
                ));
            }
        }
        Ok(())
    }
}
