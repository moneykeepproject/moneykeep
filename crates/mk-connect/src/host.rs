//! The real [`CaptureHost`] (mobile-capture.md revision 2, section B5): the capture
//! server and `cloudflared` on this computer, through the `moneykeep-server`
//! program installed next to MoneyKeep.
//!
//! - `init`/`rotate-desktop-token --json` and `configure` run as the user (the data
//!   folder is under the user's application data, owner-only, with the inbox key in
//!   `inbox.key` because the service may run under another account);
//! - `services apply --plan FILE --report FILE` installs or removes the services. On
//!   Windows it runs elevated: Windows asks the user for permission once (UAC,
//!   through PowerShell's `Start-Process -Verb RunAs`). The plan file holds the
//!   tunnel token only until the helper reads and deletes it; the report holds no
//!   token.

use std::path::{Path, PathBuf};

use mk_commands::capture_setup::{
    CaptureHost, FirewallFix, FirewallState, HostReport, InstallOutcome, InstallRequest,
    LocalAddress, PERMISSION_DECLINED, StartOverRequest, UninstallRequest, UpdateRequest,
    WifiOutcome, WifiRemove, WifiRequest,
};
use mk_core::{brand, legacy};
use serde_json::{Value, json};

/// The capture server program and the data folder.
#[derive(Debug, Clone)]
pub struct SystemHost {
    exe: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    /// The data folder from before the rename (branding.md step 6), moved by
    /// Update server.
    legacy_data_dir: Option<PathBuf>,
}

fn capture_data_dir(folder: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", folder)
        .map(|d| d.data_local_dir().join("capture-server"))
}

fn has_server(dir: &Path) -> bool {
    dir.join("server.toml").is_file()
}

impl Default for SystemHost {
    fn default() -> Self {
        Self::new()
    }
}

fn program_name() -> &'static str {
    if cfg!(windows) {
        "moneykeep-server.exe"
    } else {
        "moneykeep-server"
    }
}

/// `moneykeep-server` next to this program, or on `PATH`.
fn find_server() -> Option<PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(program_name())))
        .filter(|p| p.is_file());
    beside.or_else(|| {
        std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(program_name()))
                .find(|p| p.is_file())
        })
    })
}

/// A string as a single-quoted PowerShell literal.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The exit code [`elevation_script`] gives when the permission prompt was declined
/// (Windows' `ERROR_CANCELLED`).
pub const ERROR_CANCELLED: i32 = 1223;

/// The PowerShell command that runs `exe args…` elevated and returns its exit code;
/// [`ERROR_CANCELLED`] when the user declined the permission prompt (Start-Process
/// then fails before the program runs). Each argument is wrapped in double quotes
/// because `Start-Process` joins `-ArgumentList` with spaces.
pub fn elevation_script(exe: &Path, args: &[String]) -> String {
    let list: Vec<String> = args
        .iter()
        .map(|a| ps_quote(&format!("\"{}\"", a.replace('"', ""))))
        .collect();
    format!(
        "try {{ $p = Start-Process -FilePath {} -ArgumentList @({}) -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ErrorAction Stop }} catch {{ exit {ERROR_CANCELLED} }}; exit $p.ExitCode",
        ps_quote(&exe.display().to_string()),
        list.join(",")
    )
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o
        .open(path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.write_all(bytes).map_err(|e| e.to_string())
}

impl SystemHost {
    /// The installed server program and the standard data folder.
    pub fn new() -> Self {
        Self {
            exe: find_server(),
            data_dir: capture_data_dir(brand::FOLDER),
            legacy_data_dir: capture_data_dir(legacy::FOLDER),
        }
    }

    /// A given program and data folder (tests).
    pub fn with(exe: Option<PathBuf>, data_dir: PathBuf) -> Self {
        Self {
            exe,
            data_dir: Some(data_dir),
            legacy_data_dir: None,
        }
    }

    /// A given program, data folder and data folder from before the rename (tests).
    pub fn with_legacy(exe: Option<PathBuf>, data_dir: PathBuf, legacy_data_dir: PathBuf) -> Self {
        Self {
            exe,
            data_dir: Some(data_dir),
            legacy_data_dir: Some(legacy_data_dir),
        }
    }

    /// The data folder from before the rename while it still holds the server and
    /// the new one does not (until Update server moves it).
    fn old_data(&self) -> Option<&Path> {
        let new = self.data_dir.as_deref()?;
        self.legacy_data_dir
            .as_deref()
            .filter(|old| has_server(old) && !has_server(new))
    }

    fn exe(&self) -> Result<&Path, String> {
        self.exe.as_deref().ok_or_else(|| {
            "the capture server program (moneykeep-server) is missing: install MoneyKeep with its installer, or (developers) build with cargo xtask release"
                .to_owned()
        })
    }

    /// The data folder for the plan and report files (always the new one).
    fn dir(&self) -> Result<&Path, String> {
        self.data_dir
            .as_deref()
            .ok_or_else(|| "no application data folder on this computer".to_owned())
    }

    /// The data folder the server uses now: the one from before the rename until
    /// it is moved.
    pub fn active_dir(&self) -> Result<&Path, String> {
        match self.old_data() {
            Some(old) => Ok(old),
            None => self.dir(),
        }
    }

    fn command(&self, exe: &Path) -> std::process::Command {
        // Changed only on Windows.
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut c = std::process::Command::new(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c
    }

    /// Run the server program as the user; its standard output.
    fn output(&self, args: &[&str]) -> Result<String, String> {
        let exe = self.exe()?;
        let out = self
            .command(exe)
            .args(args)
            .output()
            .map_err(|e| format!("cannot run moneykeep-server: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr)
                .trim()
                .trim_start_matches("moneykeep-server: ")
                .chars()
                .take(500)
                .collect())
        }
    }

    /// Run the service helper with administrator rights where needed.
    fn elevated(&self, args: &[String]) -> Result<(), String> {
        let exe = self.exe()?;
        if cfg!(windows) {
            let out = self
                .command(Path::new("powershell"))
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &elevation_script(exe, args),
                ])
                .output()
                .map_err(|e| format!("cannot run PowerShell: {e}"))?;
            if out.status.success() {
                Ok(())
            } else if out.status.code() == Some(ERROR_CANCELLED) {
                // The user answered No to Windows' permission prompt.
                Err(PERMISSION_DECLINED.into())
            } else {
                Err("Windows did not give permission, or the installation stopped".into())
            }
        } else {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            self.output(&refs).map(|_| ())
        }
    }

    /// Hand a plan to `services apply` and read its report.
    fn apply(&self, plan: &Value) -> Result<Value, String> {
        let dir = self.dir()?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let plan_file = dir.join("setup-plan.json");
        let report_file = dir.join("setup-report.json");
        let _ = std::fs::remove_file(&report_file);
        let bytes = serde_json::to_vec(plan).map_err(|e| e.to_string())?;
        write_private(&plan_file, &bytes)?;
        let ran = self.elevated(&[
            "services".to_owned(),
            "apply".to_owned(),
            "--plan".to_owned(),
            plan_file.display().to_string(),
            "--report".to_owned(),
            report_file.display().to_string(),
        ]);
        let _ = std::fs::remove_file(&plan_file);
        let report: Option<Value> = std::fs::read(&report_file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        let _ = std::fs::remove_file(&report_file);
        match (report, ran) {
            (Some(r), _) if r.get("ok").and_then(Value::as_bool) == Some(true) => Ok(r),
            (Some(r), _) => Err(r
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the installation failed")
                .to_owned()),
            (None, Err(e)) => Err(e),
            (None, Ok(())) => Err("the installation gave no report".into()),
        }
    }
}

/// Empty the capture server's data folder as the user (nothing needed
/// administrator rights): only a folder named `capture-server` or holding the
/// server's `server.toml`.
fn moneykeep_server_clear(dir: &Path) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let named = dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("capture-server"));
    if !named && !has_server(dir) {
        return Err(format!(
            "{} does not look like the capture server's data folder; it was not emptied",
            dir.display()
        ));
    }
    let mut n = 0;
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        removed.map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
        n += 1;
    }
    Ok(n)
}

fn actions_of(report: &Value) -> Vec<String> {
    report
        .get("actions")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

impl CaptureHost for SystemHost {
    fn inspect(&self) -> HostReport {
        let os = std::env::consts::OS.to_owned();
        if self.exe.is_none() {
            return HostReport {
                os,
                notes: vec!["The capture server program (moneykeep-server) was not found next to MoneyKeep.".into()],
                ..HostReport::default()
            };
        }
        let old_data = self.old_data().is_some();
        match self
            .output(&["services", "status"])
            .and_then(|s| serde_json::from_str::<HostReport>(&s).map_err(|e| e.to_string()))
        {
            Ok(mut r) => {
                r.old_name |= old_data;
                r
            }
            Err(e) => HostReport {
                os,
                server_program: true,
                notes: vec![format!("The services could not be checked: {e}")],
                ..HostReport::default()
            },
        }
    }

    fn install(&self, req: &InstallRequest) -> Result<InstallOutcome, String> {
        let dir = self.active_dir()?.to_path_buf();
        let d = dir.display().to_string();
        let fresh = !dir.join("server.toml").is_file();
        let out = if fresh {
            self.output(&["init", "--data", &d, "--key-file", "--json"])?
        } else {
            self.output(&["rotate-desktop-token", "--data", &d, "--key-file", "--json"])?
        };
        let token = serde_json::from_str::<Value>(out.trim())
            .ok()
            .and_then(|v| {
                v.get("desktop_token")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .ok_or("moneykeep-server did not report a desktop token")?;
        self.output(&[
            "configure",
            "--data",
            &d,
            "--team-domain",
            &req.team_domain,
            "--aud",
            &req.aud,
            "--listen",
            &req.listen,
            "--client-url",
            &req.client_url,
            "--service-client-id",
            &req.service_client_id,
        ])?;
        let report = self.apply(&json!({
            "data_dir": dir,
            "install_server": true,
            "allow_lan": req.allow_lan,
            "tunnel_token": req.tunnel_token,
            // mobile-capture.md revision 16: replaced in this same elevated run.
            "replace_cloudflared_tunnel": req.replace_cloudflared_tunnel,
        }))?;
        Ok(InstallOutcome {
            desktop_token: token,
            local_url: format!("http://{}", req.listen),
            actions: actions_of(&report),
            cloudflared_service: report
                .get("cloudflared_service")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            cloudflared_replaced: report
                .get("cloudflared_replaced")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    fn uninstall(&self, req: &UninstallRequest) -> Result<Vec<String>, String> {
        let dir = self.active_dir()?.to_path_buf();
        let report = self.apply(&json!({
            "data_dir": dir,
            "remove_server": req.server,
            "remove_cloudflared": req.cloudflared,
        }))?;
        Ok(actions_of(&report))
    }

    fn update_server(&self, req: &UpdateRequest) -> Result<Vec<String>, String> {
        let dir = self.dir()?.to_path_buf();
        // The helper is the newly built program (next to MoneyKeep): it copies
        // itself into the install folder, and moves an installation from before the
        // rename, data folder included (branding.md step 6).
        let report = self.apply(&json!({
            "data_dir": dir,
            "update_server": true,
            "allow_lan": req.allow_lan,
            "legacy_data_dir": self.old_data(),
        }))?;
        Ok(actions_of(&report))
    }

    fn set_access_aud(
        &self,
        aud: &str,
        update: &UpdateRequest,
    ) -> Result<(bool, Vec<String>), String> {
        // mobile-capture.md revision 8: the server's own `set-aud` rewrites only
        // `access_aud`, and says whether anything changed; only then is the server
        // restarted (Update server's path, which reads server.toml at start).
        let d = self.active_dir()?.display().to_string();
        let out = self.output(&["set-aud", "--data", &d, "--aud", aud])?;
        let changed = serde_json::from_str::<Value>(out.trim())
            .ok()
            .and_then(|v| v.get("changed").and_then(Value::as_bool))
            .ok_or("moneykeep-server did not say whether server.toml changed")?;
        if !changed {
            return Ok((false, Vec::new()));
        }
        let mut done = vec![format!("server.toml access_aud set to {aud}")];
        // Restart the service so it reads server.toml again. Its program is not
        // replaced: only Update now does that (release-packaging.md).
        let dir = self.active_dir()?.to_path_buf();
        let report = self.apply(&json!({
            "data_dir": dir,
            "restart_server": true,
            "allow_lan": update.allow_lan,
        }))?;
        done.extend(actions_of(&report));
        Ok((true, done))
    }

    fn start_server(&self) -> Result<(), String> {
        let dir = self.active_dir()?.to_path_buf();
        self.apply(&json!({"data_dir": dir, "start_server": true}))
            .map(|_| ())
    }

    // ----- Wi-Fi capture (mobile-capture.md revision 10) -----------------------------

    fn wifi_addresses(&self) -> Result<Vec<LocalAddress>, String> {
        let out = self.output(&["wifi", "addresses"])?;
        serde_json::from_str(out.trim())
            .map_err(|e| format!("the address list was not understood: {e}"))
    }

    fn wifi_install(&self, req: &WifiRequest) -> Result<WifiOutcome, String> {
        let dir = self.active_dir()?.to_path_buf();
        let d = dir.display().to_string();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let fresh = !dir.join("server.toml").is_file();
        // 1. The server's data folder and a desktop token MoneyKeep keeps.
        let token = if fresh {
            Some(self.output(&["init", "--data", &d, "--key-file", "--json"])?)
        } else if req.new_desktop_token {
            Some(self.output(&["rotate-desktop-token", "--data", &d, "--key-file", "--json"])?)
        } else {
            None
        };
        let desktop_token = match token {
            Some(out) => Some(
                serde_json::from_str::<Value>(out.trim())
                    .ok()
                    .and_then(|v| {
                        v.get("desktop_token")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .ok_or("moneykeep-server did not report a desktop token")?,
            ),
            None => None,
        };
        // 2. server.toml and the certificates (keys in a sealed file: the service
        //    may run under another account than the user's credential store).
        let https = req.https_port.to_string();
        let http = req.http_port.to_string();
        let mut args = vec![
            "wifi",
            "configure",
            "--data",
            &d,
            "--address",
            &req.address,
            "--name",
            &req.name,
            "--https-port",
            &https,
            "--http-port",
            &http,
            "--key-file",
        ];
        if !req.computer.is_empty() {
            args.extend(["--computer", req.computer.as_str()]);
        }
        let made: Value = serde_json::from_str(self.output(&args)?.trim())
            .map_err(|e| format!("moneykeep-server's answer was not understood: {e}"))?;
        // 3. The service (installed, or restarted to read the new settings) and the
        //    firewall rule: one permission prompt on Windows.
        let installed =
            self.inspect().server != mk_commands::capture_setup::ServiceState::NotInstalled;
        let report = self.apply(&json!({
            "data_dir": dir,
            "install_server": !installed,
            "restart_server": installed,
            "allow_lan": req.allow_lan,
            "firewall_rule": {
                "name": req.firewall.name,
                "ports": req.firewall.ports,
                "profiles": req.firewall.profiles,
            },
        }))?;
        let mut actions = vec![
            if made.get("ca_created").and_then(Value::as_bool) == Some(true) {
                format!(
                    "certificate authority \"{}\" made",
                    made.get("ca_name").and_then(Value::as_str).unwrap_or("")
                )
            } else {
                "certificate authority kept".to_owned()
            },
        ];
        actions.push(format!(
            "server certificate for {} made or kept",
            req.address
        ));
        let more = actions_of(&report);
        let firewall_added = more.iter().any(|a| a.starts_with("firewall rule"));
        actions.extend(more);
        // 4. Does it answer on the address?
        let check: Value = self
            .output(&["wifi", "check", "--data", &d, "--wait", "20"])
            .ok()
            .and_then(|o| serde_json::from_str(o.trim()).ok())
            .unwrap_or(Value::Null);
        let num = |k: &str| made.get(k).and_then(Value::as_i64).unwrap_or(0);
        Ok(WifiOutcome {
            desktop_token,
            local_url: format!(
                "http://127.0.0.1:{}",
                mk_commands::capture_setup::SERVER_PORT
            ),
            ca_name: made
                .get("ca_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            fingerprint: made
                .get("fingerprint")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            ca_created: made.get("ca_created").and_then(Value::as_bool) == Some(true),
            ca_not_after: num("ca_not_after"),
            cert_not_before: num("cert_not_before"),
            cert_not_after: num("cert_not_after"),
            actions,
            firewall_added,
            answered: check.get("ok").and_then(Value::as_bool) == Some(true),
            check_error: check
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }

    fn wifi_remove(&self, req: &WifiRemove) -> Result<Vec<String>, String> {
        let dir = self.active_dir()?.to_path_buf();
        let d = dir.display().to_string();
        let out: Value = serde_json::from_str(
            self.output(&["wifi", "remove", "--data", &d, "--key-file"])?
                .trim(),
        )
        .unwrap_or(Value::Null);
        let mut done = actions_of(&out);
        let report = self.apply(&json!({
            "data_dir": dir,
            "restart_server": true,
            "allow_lan": req.allow_lan,
            "remove_firewall_rule": req.firewall_rule,
        }))?;
        done.extend(actions_of(&report));
        Ok(done)
    }

    /// Start over (mobile-capture.md revision 17): the services, the firewall rule
    /// and the data folder in one `services apply` (one permission prompt on
    /// Windows when anything needs administrator rights); then the emptied data
    /// folder itself, best effort.
    fn start_over(&self, req: &StartOverRequest) -> Result<Vec<String>, String> {
        let dir = self.active_dir()?.to_path_buf();
        let mut done = Vec::new();
        if req.needs_permission() {
            let report = self.apply(&json!({
                "data_dir": dir,
                "remove_server": req.server,
                "remove_cloudflared": req.cloudflared,
                "remove_cloudflared_tunnel": req.cloudflared_tunnel,
                "remove_firewall_rule": req.firewall_rule,
                "clear_data_dir": req.data_folder,
            }))?;
            done.extend(actions_of(&report));
        } else if req.data_folder {
            let n = moneykeep_server_clear(&dir)?;
            done.push(format!(
                "capture server data folder emptied ({n} items removed)"
            ));
        }
        if req.data_folder && std::fs::remove_dir(&dir).is_ok() {
            done.push("capture server data folder removed".to_owned());
        }
        Ok(done)
    }

    /// Revision 18: `services firewall-check` (reads only, no permission prompt).
    fn firewall_check(&self, rule_name: &str) -> Result<FirewallState, String> {
        let out = self.output(&["services", "firewall-check", "--rule", rule_name])?;
        serde_json::from_str(&out)
            .map_err(|e| format!("the firewall check was not understood: {e}"))
    }

    /// Revision 18: the rule put back and Windows' Block rules removed in one
    /// `services apply` (one permission prompt on Windows).
    fn firewall_fix(&self, req: &FirewallFix) -> Result<Vec<String>, String> {
        let dir = self.active_dir()?.to_path_buf();
        let report = self.apply(&json!({
            "data_dir": dir,
            "firewall_rule": req.add_rule.as_ref().map(|r| json!({
                "name": r.name,
                "ports": r.ports,
                "profiles": r.profiles,
            })),
            "remove_block_rules": req.remove_block_rules,
        }))?;
        Ok(actions_of(&report))
    }

    /// The operating system's resolver (hosts file, the router's or company's DNS),
    /// as a phone on the same network would ask it. Not found is an empty list.
    fn resolve_name(&self, name: &str) -> Result<Vec<String>, String> {
        use std::net::ToSocketAddrs;
        let mut out: Vec<String> = Vec::new();
        if let Ok(list) = (name, 0u16).to_socket_addrs() {
            for a in list {
                let ip = a.ip().to_string();
                if !out.contains(&ip) {
                    out.push(ip);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn elevation_quotes_paths() {
        let s = elevation_script(
            Path::new("C:\\Program Files\\MoneyKeep\\moneykeep-server.exe"),
            &[
                "services".into(),
                "--plan".into(),
                "C:\\Users\\O'Neil\\plan.json".into(),
            ],
        );
        assert!(s.starts_with(
            "try { $p = Start-Process -FilePath 'C:\\Program Files\\MoneyKeep\\moneykeep-server.exe'"
        ));
        // release-packaging.md: a declined permission prompt gives its own exit code.
        assert!(
            s.contains("-ErrorAction Stop } catch { exit 1223 }; exit $p.ExitCode"),
            "{s}"
        );
        assert!(
            s.contains("@('\"services\"','\"--plan\"','\"C:\\Users\\O''Neil\\plan.json\"')"),
            "{s}"
        );
        assert!(s.contains("-Verb RunAs -Wait -PassThru"));
    }

    /// branding.md step 6: until Update server moves it, the data folder from before
    /// the rename is the one in use; the plan and report files go to the new one.
    #[test]
    fn old_data_folder_is_used_until_moved() {
        let root = tempfile::tempdir().unwrap();
        let (new, old) = (root.path().join("new"), root.path().join("old"));
        let h = SystemHost::with_legacy(None, new.clone(), old.clone());
        assert_eq!(h.active_dir().unwrap(), new);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("server.toml"), "").unwrap();
        assert_eq!(h.active_dir().unwrap(), old);
        assert_eq!(h.old_data(), Some(old.as_path()));
        assert_eq!(h.dir().unwrap(), new);
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("server.toml"), "").unwrap();
        assert_eq!(h.active_dir().unwrap(), new);
        assert_eq!(h.old_data(), None);
    }

    #[test]
    fn missing_program_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let h = SystemHost::with(None, dir.path().to_path_buf());
        let r = h.inspect();
        assert!(!r.server_program);
        assert!(r.notes[0].contains("moneykeep-server"));
        let e = h.install(&InstallRequest::default()).unwrap_err();
        assert!(e.contains("cargo xtask release"), "{e}");
    }
}
