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
//! - an existing `cloudflared` service running a different tunnel is never replaced,
//!   unless the desktop found that its tunnel no longer exists in the account and
//!   names that tunnel in the plan (mobile-capture.md revision 16: "Replace it"):
//!   then it is removed (`cloudflared service uninstall`) in the same elevated run,
//!   before `cloudflared` is installed for the new tunnel.
//!
//! Update server also moves an installation made before the product was renamed
//! (branding.md step 6): the old-name service, install folder and data folder.
//!
//! Everything that touches the operating system sits behind [`ServiceManager`],
//! [`SignatureChecker`] and [`Downloader`], so the rules are tested with fakes. The
//! Windows, Linux and macOS service managers all compile on every system; only the
//! few calls into the Windows API (`windows::WindowsApi`) have a Windows-only
//! implementation, with a stand-in elsewhere.

use std::path::{Path, PathBuf};

use mk_core::{brand, legacy};
use serde::{Deserialize, Serialize};

/// The server's Windows service name.
pub const SERVER_SERVICE: &str = "MoneyKeepCapture";
/// The server's service display name.
pub const SERVER_DISPLAY: &str = "MoneyKeep phone capture server";
/// The server's systemd user unit.
pub const SERVER_UNIT: &str = "moneykeep-capture.service";
/// The server's launchd agent label.
pub const SERVER_LABEL: &str = "com.moneykeep.capture-server";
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
    /// This program's capture version (release-packaging.md): the desktop offers
    /// Update now only when it equals its own.
    #[serde(default)]
    pub program_capture_version: String,
    /// The program the server's service runs, when installed.
    #[serde(default)]
    pub server_path: Option<String>,
    /// The server is installed under its name from before the rename (branding.md
    /// step 6): Update server moves it.
    #[serde(default)]
    pub old_name: bool,
    /// The tunnel the `cloudflared` service runs (its id), when its command line
    /// shows it (mobile-capture.md revision 16). Never the token itself.
    #[serde(default)]
    pub cloudflared_tunnel: Option<String>,
    /// The account that tunnel belongs to (the account id in its token), when known.
    #[serde(default)]
    pub cloudflared_account: Option<String>,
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
    /// Stop and delete the `cloudflared` service without the `cloudflared` program
    /// (Windows: `sc.exe stop` and `sc.exe delete`), when `service uninstall` failed.
    fn delete_cloudflared_service(&self) -> Result<(), String> {
        Err("the cloudflared service can only be removed with cloudflared here".into())
    }
    /// Revision 16b: delete `cloudflared`'s Windows event-log source key
    /// ([`CLOUDFLARED_EVENT_LOG_KEY`]), which `sc.exe delete` leaves behind and which
    /// makes the next `cloudflared service install` fail. `Ok(true)` when it was
    /// there and was deleted; other systems have none.
    fn delete_cloudflared_event_log(&self) -> Result<bool, String> {
        Ok(false)
    }
    /// Add Wi-Fi capture's inbound firewall rule (mobile-capture.md revision 10):
    /// `Ok(true)` when added, `Ok(false)` when this system has no firewall MoneyKeep
    /// manages (the setup explains what to do instead).
    fn add_firewall_rule(&self, rule: &FirewallRule) -> Result<bool, String> {
        let _ = rule;
        Ok(false)
    }
    /// Remove the rule by name: `Ok(true)` when this system has such rules.
    fn remove_firewall_rule(&self, name: &str) -> Result<bool, String> {
        let _ = name;
        Ok(false)
    }
    /// Revision 18: the inbound firewall rules named `rule_name`, and the rules
    /// that name the program `program` (a file name, `moneykeep-server.exe`).
    /// `Ok(None)` when this system has no firewall MoneyKeep manages.
    fn firewall_scan(
        &self,
        rule_name: &str,
        program: &str,
    ) -> Result<Option<FirewallScan>, String> {
        let _ = (rule_name, program);
        Ok(None)
    }
    /// Revision 18: the networks this computer is on and how Windows treats each.
    fn network_profiles(&self) -> Result<Vec<NetProfile>, String> {
        Ok(Vec::new())
    }
    /// Revision 18: remove one firewall rule by its id (Windows' rule `Name`).
    fn remove_firewall_rule_id(&self, id: &str) -> Result<(), String> {
        let _ = id;
        Err("this system's firewall is not managed by MoneyKeep".into())
    }
}

/// A firewall rule as the system reports it (revision 18).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundRule {
    /// The rule's id (Windows: its `Name`, often a GUID).
    pub id: String,
    pub display_name: String,
    pub enabled: bool,
    /// `Allow` or `Block`.
    pub action: String,
    /// `Inbound` or `Outbound`.
    pub direction: String,
    /// The program the rule names, when it names one.
    #[serde(default)]
    pub program: String,
}

impl FoundRule {
    fn inbound(&self) -> bool {
        self.direction.eq_ignore_ascii_case("inbound")
    }
    fn is(&self, action: &str) -> bool {
        self.action.eq_ignore_ascii_case(action)
    }
    /// The rule names this program (by file name, any folder, any case).
    fn names_program(&self, program: &str) -> bool {
        let p = self.program.trim().trim_matches('"');
        let file = p.rsplit(['\\', '/']).next().unwrap_or(p);
        !file.is_empty() && file.eq_ignore_ascii_case(program)
    }
}

/// What [`ServiceManager::firewall_scan`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallScan {
    /// The rules with the rule's display name.
    #[serde(default)]
    pub named: Vec<FoundRule>,
    /// The rules that name the program.
    #[serde(default)]
    pub program_rules: Vec<FoundRule>,
}

/// A network the computer is on (revision 18).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetProfile {
    pub name: String,
    #[serde(default)]
    pub interface: String,
    /// `Public`, `Private` or `DomainAuthenticated`.
    pub category: String,
}

/// The state of Wi-Fi capture's firewall rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleState {
    Ok,
    #[default]
    Missing,
    Disabled,
}

/// `services firewall-check` (revision 18): MoneyKeep's rule, Windows' own Block
/// rules for the capture server, and the networks Windows treats as Public.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallCheck {
    /// This system's firewall is one MoneyKeep manages (Windows).
    pub managed: bool,
    pub rule: RuleState,
    /// Inbound Block rules naming `moneykeep-server.exe` (Windows makes these when
    /// its "allow access" pop-up is dismissed). Allow rules are never listed.
    #[serde(default)]
    pub block_rules: Vec<FoundRule>,
    /// The networks Windows treats as Public.
    #[serde(default)]
    pub public_networks: Vec<String>,
    /// A check that could not be made, in words.
    #[serde(default)]
    pub error: Option<String>,
}

/// The program Windows' own rules name.
pub const SERVER_EXE: &str = "moneykeep-server.exe";

/// Check the firewall (revision 18) through `sm`.
pub fn firewall_check(sm: &dyn ServiceManager, rule_name: &str) -> FirewallCheck {
    let mut c = FirewallCheck::default();
    match sm.firewall_scan(rule_name, SERVER_EXE) {
        Ok(None) => {}
        Ok(Some(scan)) => {
            c.managed = true;
            let ours: Vec<&FoundRule> = scan
                .named
                .iter()
                .filter(|r| r.display_name == rule_name && r.inbound() && r.is("Allow"))
                .collect();
            c.rule = if ours.iter().any(|r| r.enabled) {
                RuleState::Ok
            } else if ours.is_empty() {
                RuleState::Missing
            } else {
                RuleState::Disabled
            };
            c.block_rules = block_rules(&scan);
        }
        Err(e) => c.error = Some(e),
    }
    match sm.network_profiles() {
        Ok(list) => {
            c.public_networks = list
                .into_iter()
                .filter(|n| n.category.eq_ignore_ascii_case("public"))
                .map(|n| {
                    if n.name.is_empty() {
                        n.interface
                    } else {
                        n.name
                    }
                })
                .collect();
        }
        Err(e) => {
            c.error.get_or_insert(e);
        }
    }
    c
}

/// The inbound Block rules naming the capture server (never an Allow rule).
fn block_rules(scan: &FirewallScan) -> Vec<FoundRule> {
    scan.program_rules
        .iter()
        .filter(|r| r.inbound() && r.is("Block") && r.names_program(SERVER_EXE))
        .cloned()
        .collect()
}

/// `services repair-firewall --data DIR` (revision 18, the installer, as
/// administrator): when `server.toml` has Wi-Fi capture on and the rule is missing
/// or disabled, put it back (the same rule Wi-Fi setup makes). Returns what was done.
pub fn repair_firewall(
    sm: &dyn ServiceManager,
    config: &crate::Config,
) -> Result<Vec<String>, String> {
    if config.wifi_address.trim().is_empty() {
        return Ok(vec!["Wi-Fi capture is off: nothing to repair".into()]);
    }
    let check = firewall_check(sm, mk_capture_api::FIREWALL_RULE);
    if !check.managed {
        return Ok(vec![
            "this system's firewall is not managed by MoneyKeep".into(),
        ]);
    }
    if check.rule == RuleState::Ok {
        return Ok(vec![format!(
            "firewall rule \"{}\" is in place",
            mk_capture_api::FIREWALL_RULE
        )]);
    }
    let rule = FirewallRule {
        name: mk_capture_api::FIREWALL_RULE.to_owned(),
        ports: vec![config.wifi_https_port, config.wifi_http_port],
        profiles: vec!["Private".into(), "Domain".into()],
        program: sm.server_path(),
    };
    sm.add_firewall_rule(&rule)?;
    Ok(vec![format!(
        "firewall rule \"{}\" put back for ports {} and {} (Private and Domain networks only)",
        rule.name, config.wifi_https_port, config.wifi_http_port
    )])
}

/// An inbound rule for Wi-Fi capture's two ports (revision 10). Only the Private
/// and Domain network profiles are ever used: never Public.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirewallRule {
    pub name: String,
    pub ports: Vec<u16>,
    pub profiles: Vec<String>,
    /// The program the rule is limited to (the installed server), when known.
    #[serde(default)]
    pub program: Option<PathBuf>,
}

impl FirewallRule {
    /// The profiles kept: Private and Domain only, in that order.
    pub fn safe_profiles(&self) -> Vec<&'static str> {
        ["Private", "Domain"]
            .into_iter()
            .filter(|p| self.profiles.iter().any(|q| q.eq_ignore_ascii_case(p)))
            .collect()
    }
}

/// The PowerShell commands (Windows Defender Firewall, `New-NetFirewallRule`) that
/// replace the rule: an earlier rule of the same name is removed first.
pub fn firewall_script(rule: &FirewallRule) -> Result<String, String> {
    let profiles = rule.safe_profiles();
    if profiles.is_empty() || rule.ports.is_empty() || rule.name.trim().is_empty() {
        return Err(
            "the firewall rule needs a name, ports and the Private or Domain profile".into(),
        );
    }
    let q = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let ports: Vec<String> = rule.ports.iter().map(u16::to_string).collect();
    let program = rule
        .program
        .as_ref()
        .map(|p| format!(" -Program {}", q(&p.display().to_string())))
        .unwrap_or_default();
    Ok(format!(
        "Remove-NetFirewallRule -DisplayName {name} -ErrorAction SilentlyContinue; \
         New-NetFirewallRule -DisplayName {name} -Description {desc} -Direction Inbound -Action Allow \
         -Protocol TCP -LocalPort {ports} -Profile {profiles}{program} | Out-Null",
        name = q(&rule.name),
        desc = q("Lets phones on your home or office network reach MoneyKeep phone capture."),
        ports = ports.join(","),
        profiles = profiles.join(","),
    ))
}

fn ps_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Revision 18: the PowerShell script that lists the rules named `rule_name` and
/// the rules naming `program` (by file name) as one JSON object
/// `{"named": [...], "program_rules": [...]}`; reads only (no administrator rights).
pub fn firewall_scan_script(rule_name: &str, program: &str) -> String {
    let row = "ForEach-Object { $f = $_ | Get-NetFirewallApplicationFilter; [pscustomobject]@{ id = [string]$_.Name; display_name = [string]$_.DisplayName; enabled = ([string]$_.Enabled -eq 'True'); action = [string]$_.Action; direction = [string]$_.Direction; program = [string]$f.Program } }";
    format!(
        "$ErrorActionPreference = 'SilentlyContinue'; \
         $named = @(Get-NetFirewallRule -DisplayName {name} | {row}); \
         $prog = @(Get-NetFirewallApplicationFilter | Where-Object {{ $_.Program -and ((Split-Path -Leaf $_.Program) -ieq {program}) }} | Get-NetFirewallRule | {row}); \
         ConvertTo-Json -Depth 4 -Compress -InputObject ([pscustomobject]@{{ named = $named; program_rules = $prog }})",
        name = ps_literal(rule_name),
        program = ps_literal(program),
    )
}

/// One object or a list of them (PowerShell's ConvertTo-Json writes a single
/// element without the list).
fn one_or_many<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Vec<T> {
    match v {
        serde_json::Value::Array(a) => a
            .into_iter()
            .filter_map(|x| serde_json::from_value(x).ok())
            .collect(),
        serde_json::Value::Null => Vec::new(),
        other => serde_json::from_value(other).ok().into_iter().collect(),
    }
}

/// Read [`firewall_scan_script`]'s output.
pub fn parse_firewall_scan(json: &str) -> Result<FirewallScan, String> {
    let text = json.trim();
    if text.is_empty() {
        return Ok(FirewallScan::default());
    }
    let mut v: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("the firewall list was not understood: {e}"))?;
    Ok(FirewallScan {
        named: one_or_many(
            v.get_mut("named")
                .map(serde_json::Value::take)
                .unwrap_or_default(),
        ),
        program_rules: one_or_many(
            v.get_mut("program_rules")
                .map(serde_json::Value::take)
                .unwrap_or_default(),
        ),
    })
}

/// Revision 18: the networks and their category, as JSON.
pub const NETWORK_PROFILES_SCRIPT: &str = "$ErrorActionPreference = 'SilentlyContinue'; ConvertTo-Json -Compress -InputObject @(Get-NetConnectionProfile | ForEach-Object { [pscustomobject]@{ name = [string]$_.Name; interface = [string]$_.InterfaceAlias; category = [string]$_.NetworkCategory } })";

/// Read [`NETWORK_PROFILES_SCRIPT`]'s output.
pub fn parse_network_profiles(json: &str) -> Result<Vec<NetProfile>, String> {
    let text = json.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let v: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| format!("the network list was not understood: {e}"))?;
    Ok(one_or_many(v))
}

/// Revision 18: remove one rule by its id (`Name`).
pub fn firewall_remove_id_script(id: &str) -> String {
    format!(
        "Remove-NetFirewallRule -Name {} -ErrorAction Stop",
        ps_literal(id)
    )
}

/// The PowerShell command removing the rule by name.
pub fn firewall_remove_script(name: &str) -> String {
    format!(
        "Remove-NetFirewallRule -DisplayName '{}' -ErrorAction SilentlyContinue",
        name.replace('\'', "''")
    )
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

/// The installation from before the rename (branding.md step 6): the old-name
/// service's controls and its install folder.
pub struct Legacy<'a> {
    pub sm: &'a dyn ServiceManager,
    pub install_dir: &'a Path,
}

impl std::fmt::Debug for Legacy<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Legacy")
            .field("install_dir", &self.install_dir)
            .finish_non_exhaustive()
    }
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
    /// The installation from before the rename, moved by Update server.
    pub legacy: Option<Legacy<'a>>,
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
    install_dir_named(brand::FOLDER, &brand::FOLDER.to_lowercase())
}

/// The install folder from before the rename (branding.md step 6).
pub fn legacy_install_dir() -> PathBuf {
    install_dir_named(legacy::FOLDER, legacy::FOLDER_LOWER)
}

fn install_dir_named(folder: &str, lower: &str) -> PathBuf {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    if cfg!(windows) {
        std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Program Files"))
            .join(folder)
            .join("capture")
    } else if cfg!(target_os = "macos") {
        home()
            .join("Library/Application Support")
            .join(folder)
            .join("capture")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join(lower)
            .join("capture")
    }
}

/// `cloudflared`'s Windows event-log source (mobile-capture.md revision 16b).
pub const CLOUDFLARED_EVENT_LOG_KEY: &str =
    r"HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\Cloudflared";

/// `cloudflared service install` failed only because its event-log source already
/// exists (revision 16b: "Cannot install event logger: … registry key already
/// exists").
pub fn event_logger_only(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("cannot install event logger") && e.contains("already exists")
}

/// Install the `cloudflared` service (revision 16b): a stale event-log source is
/// removed first when no `cloudflared` service exists, and an install that reports
/// only the event-logger error while the service now exists counts as installed.
fn install_cloudflared(
    sm: &dyn ServiceManager,
    cf: &Path,
    token: &str,
    report: &mut Report,
) -> Result<(), String> {
    if sm.cloudflared_service().is_none() && sm.delete_cloudflared_event_log()? {
        report
            .actions
            .push("stale cloudflared event-log entry removed".into());
    }
    match sm.install_cloudflared_service(cf, token) {
        Ok(()) => Ok(()),
        Err(e) if event_logger_only(&e) && sm.cloudflared_service().is_some() => {
            report.actions.push(
                "note: cloudflared could not register its event logger (the entry already exists); the service is installed"
                    .into(),
            );
            Ok(())
        }
        Err(e) => Err(e),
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
    /// The data folder from before the rename (branding.md step 6): Update server
    /// moves it to `data_dir` when `data_dir` has no server yet.
    #[serde(default)]
    pub legacy_data_dir: Option<PathBuf>,
    /// Add Wi-Fi capture's inbound firewall rule (revision 10).
    #[serde(default)]
    pub firewall_rule: Option<FirewallRule>,
    /// Remove the firewall rule of this name (Remove Wi-Fi capture).
    #[serde(default)]
    pub remove_firewall_rule: Option<String>,
    /// Revision 18: remove these firewall rules (by id) — only those that are
    /// inbound Block rules naming the capture server when the plan runs.
    #[serde(default)]
    pub remove_block_rules: Vec<String>,
    /// Restart the server's service (Wi-Fi settings changed) when it is installed.
    #[serde(default)]
    pub restart_server: bool,
    /// Revision 16: the `cloudflared` service found here runs this tunnel, which no
    /// longer exists in the account; replace it with the one for `tunnel_token`.
    /// Only a service running exactly this tunnel is replaced.
    #[serde(default)]
    pub replace_cloudflared_tunnel: Option<String>,
    /// Revision 17 (Start over): remove the `cloudflared` service (with
    /// `remove_cloudflared`) only while it runs this tunnel.
    #[serde(default)]
    pub remove_cloudflared_tunnel: Option<String>,
    /// Revision 17: empty the capture server's data folder (certificates, paired
    /// phones, the inbox), after its service was removed.
    #[serde(default)]
    pub clear_data_dir: bool,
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
    /// The `cloudflared` service of a deleted tunnel was removed first (revision 16).
    #[serde(default)]
    pub cloudflared_replaced: bool,
    pub error: Option<String>,
}

/// Revision 18: Windows' own Block rules for the capture server, removed by id —
/// checked again first, so an Allow rule (or any rule not naming the server) is
/// never removed whatever the plan says.
fn remove_block_rules(
    plan: &Plan,
    sm: &dyn ServiceManager,
    report: &mut Report,
) -> Result<(), String> {
    let found = sm
        .firewall_scan(mk_capture_api::FIREWALL_RULE, SERVER_EXE)?
        .map(|s| block_rules(&s))
        .unwrap_or_default();
    for id in &plan.remove_block_rules {
        match found.iter().find(|r| r.id == *id) {
            Some(r) => {
                sm.remove_firewall_rule_id(id)?;
                report.actions.push(format!(
                    "Windows' Block rule \"{}\" for {SERVER_EXE} removed",
                    r.display_name
                ));
            }
            None => report.actions.push(format!(
                "firewall rule {id} was left alone: it is not a Block rule for {SERVER_EXE}"
            )),
        }
    }
    Ok(())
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
    if let Some(old) = &env.legacy
        && (old.sm.server_state() != State::NotInstalled || old_data(plan).is_some())
    {
        return migrate(plan, exe, env, old, report);
    }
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

/// The data folder from before the rename, when it holds a server and the new data
/// folder does not.
fn old_data(plan: &Plan) -> Option<&Path> {
    plan.legacy_data_dir.as_deref().filter(|old| {
        *old != plan.data_dir
            && old.join(crate::config::CONFIG_FILE).is_file()
            && !plan.data_dir.join(crate::config::CONFIG_FILE).is_file()
    })
}

/// Files of the desktop's hand-over with the helper, never moved with the data.
const HANDOVER: [&str; 2] = ["setup-plan.json", "setup-report.json"];

/// Copy the folder `from` into `to` (files already in `to` are kept) and check each
/// copy byte for byte. Returns the files and folders created, deepest last, so a
/// failure can remove exactly them.
fn copy_verified(
    from: &Path,
    to: &Path,
    created: &mut Vec<PathBuf>,
    depth: usize,
) -> Result<(), String> {
    if depth > 16 {
        return Err(format!("{} is nested too deeply", from.display()));
    }
    if !to.exists() {
        std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
        created.push(to.to_path_buf());
    }
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", from.display()))?;
        let name = entry.file_name();
        if depth == 0 && HANDOVER.iter().any(|h| name == *h) {
            continue;
        }
        let (src, dst) = (entry.path(), to.join(&name));
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            copy_verified(&src, &dst, created, depth + 1)?;
        } else if kind.is_file() {
            if dst.exists() {
                return Err(format!("{} already exists", dst.display()));
            }
            std::fs::copy(&src, &dst).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
            created.push(dst.clone());
            let same = match (std::fs::read(&src), std::fs::read(&dst)) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if !same {
                return Err(format!(
                    "the copy of {} differs from the original",
                    src.display()
                ));
            }
        }
    }
    Ok(())
}

/// Remove what [`copy_verified`] created (files first, then the folders it made).
fn remove_created(created: &[PathBuf]) {
    for p in created.iter().rev() {
        if p.is_dir() {
            let _ = std::fs::remove_dir(p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Remove `dir` and then its parent folder when that is left empty.
fn remove_with_empty_parent(dir: &Path) -> std::io::Result<()> {
    std::fs::remove_dir_all(dir)?;
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    Ok(())
}

/// branding.md step 6: Update server over an installation from before the rename.
/// The old-name service is stopped, the data folder copied and checked, the new
/// service installed from the new install folder with the same arguments and the new
/// data folder, started and health-checked; only then are the old service, data
/// folder and install folder removed. On failure the new service and the copies are
/// removed and the old service is started again.
fn migrate(
    plan: &Plan,
    exe: &Path,
    env: &Env<'_>,
    old: &Legacy<'_>,
    report: &mut Report,
) -> Result<(), String> {
    let sm = env.sm;
    let old_installed = old.sm.server_state() != State::NotInstalled;
    let old_data = old_data(plan);
    let args = server_args(&plan.data_dir, plan.allow_lan);
    if old_installed {
        old.sm.stop_server(std::time::Duration::from_secs(30))?;
        report
            .actions
            .push("the capture server under its old name stopped".into());
    }
    let mut created = Vec::new();
    let restore = |why: String, created: &[PathBuf]| -> Result<(), String> {
        let _ = sm.uninstall_server();
        remove_created(created);
        if old_installed {
            let _ = old.sm.start_server();
            return Err(format!(
                "{why} The capture server under its old name was started again."
            ));
        }
        Err(why)
    };
    if sm.server_state() != State::NotInstalled
        && let Err(e) = sm.stop_server(std::time::Duration::from_secs(30))
    {
        return restore(
            format!("The capture server could not be stopped: {e}."),
            &created,
        );
    }
    if let Some(from) = old_data {
        if let Err(e) = copy_verified(from, &plan.data_dir, &mut created, 0) {
            return restore(
                format!("The data folder could not be copied: {e}."),
                &created,
            );
        }
        report
            .actions
            .push(format!("data folder copied to {}", plan.data_dir.display()));
    }
    let target = match install_copy(exe, env.install_dir) {
        Ok(t) => t,
        Err(e) => return restore(format!("{e}."), &created),
    };
    if let Err(e) = sm.install_server(&target, &args) {
        return restore(
            format!("The new server could not be started: {e}."),
            &created,
        );
    }
    if !env.probe.healthy(&plan.data_dir) {
        return restore(
            "The new server did not answer its health check.".into(),
            &created,
        );
    }
    // The new installation works: now the old one goes.
    if old_installed {
        match old.sm.uninstall_server() {
            Ok(()) => report
                .actions
                .push("the service with the old name removed".into()),
            Err(e) => report.actions.push(format!(
                "the service with the old name could not be removed: {e}"
            )),
        }
    }
    if let Some(from) = old_data {
        match remove_with_empty_parent(from) {
            Ok(()) => report
                .actions
                .push(format!("old data folder {} deleted", from.display())),
            Err(e) => report.actions.push(format!(
                "old data folder {} could not be deleted: {e}",
                from.display()
            )),
        }
    }
    if old.install_dir != env.install_dir && old.install_dir.exists() {
        match remove_with_empty_parent(old.install_dir) {
            Ok(()) => report.actions.push(format!(
                "old install folder {} deleted",
                old.install_dir.display()
            )),
            Err(e) => report.actions.push(format!(
                "old install folder {} could not be deleted: {e}",
                old.install_dir.display()
            )),
        }
    }
    report.actions.push(format!(
        "capture server moved to the {SERVER_SERVICE} service and running"
    ));
    Ok(())
}

fn apply_inner(plan: &Plan, exe: &Path, env: &Env<'_>, report: &mut Report) -> Result<(), String> {
    let (sm, sig, dl, can_download, tmp) = (env.sm, env.sig, env.dl, env.can_download, env.tmp);
    if plan.update_server {
        update(plan, exe, env, report)?;
    }
    if plan.remove_cloudflared {
        remove_cloudflared(plan, sm, report)?;
    }
    if let Some(name) = &plan.remove_firewall_rule
        && sm.remove_firewall_rule(name)?
    {
        report
            .actions
            .push(format!("firewall rule \"{name}\" removed"));
    }
    if !plan.remove_block_rules.is_empty() {
        remove_block_rules(plan, sm, report)?;
    }
    if plan.remove_server && sm.server_state() != State::NotInstalled {
        sm.uninstall_server()?;
        report.actions.push("capture server service removed".into());
    }
    if plan.clear_data_dir {
        let n = clear_data_dir(&plan.data_dir)?;
        report.actions.push(format!(
            "capture server data folder emptied ({n} items removed)"
        ));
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
    } else if plan.restart_server && sm.server_state() != State::NotInstalled {
        sm.stop_server(std::time::Duration::from_secs(30))?;
        sm.start_server()?;
        report.actions.push("capture server restarted".into());
    }
    if let Some(rule) = &plan.firewall_rule {
        let mut rule = rule.clone();
        if rule.program.is_none() {
            rule.program = sm.server_path();
        }
        if sm.add_firewall_rule(&rule)? {
            let ports: Vec<String> = rule.ports.iter().map(u16::to_string).collect();
            report.actions.push(format!(
                "firewall rule \"{}\" added for ports {} ({} networks only)",
                rule.name,
                ports.join(" and "),
                rule.safe_profiles().join(" and ")
            ));
        } else {
            report.actions.push(
                "no firewall rule was added: this system's firewall is not managed by MoneyKeep (see the help)"
                    .into(),
            );
        }
    }
    if let Some(token) = &plan.tunnel_token {
        let mut replace = false;
        if let Some((_, command_line)) = sm.cloudflared_service() {
            if command_line.contains(token.as_str()) {
                report
                    .actions
                    .push("cloudflared already runs this tunnel".into());
                return start_if(plan, sm, report);
            }
            let runs = tunnel_of(&command_line).0;
            match (&plan.replace_cloudflared_tunnel, runs) {
                (Some(want), Some(have)) if *want == have => replace = true,
                _ => {
                    return Err(
                        "A cloudflared service for another tunnel is already installed on this computer; it was not replaced. Choose \"Add to my existing tunnel\" in MoneyKeep."
                            .into(),
                    );
                }
            }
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
        if replace {
            // Revision 16: `cloudflared service uninstall` removes the Windows
            // service (Cloudflare's "Run as a service on Windows" page,
            // <https://developers.cloudflare.com/tunnel/advanced/local-management/as-a-service/windows/>);
            // stop and delete it directly when that fails.
            if let Err(first) = sm.uninstall_cloudflared_service(&cf) {
                sm.delete_cloudflared_service().map_err(|e| {
                    format!("The cloudflared service of the deleted tunnel could not be removed: {first}; {e}")
                })?;
            }
            report.cloudflared_replaced = true;
            report
                .actions
                .push("cloudflared service of a deleted tunnel removed".into());
        }
        install_cloudflared(sm, &cf, token, report)?;
        report.cloudflared_service = true;
        report
            .actions
            .push("cloudflared installed as a service for the tunnel".into());
    }
    start_if(plan, sm, report)
}

/// Remove the `cloudflared` service: with `cloudflared service uninstall`, else
/// stopped and deleted directly (revision 16); with `remove_cloudflared_tunnel`
/// only while it runs that tunnel (Start over, revision 17).
fn remove_cloudflared(
    plan: &Plan,
    sm: &dyn ServiceManager,
    report: &mut Report,
) -> Result<(), String> {
    let Some((_, line)) = sm.cloudflared_service() else {
        return Ok(());
    };
    if let Some(want) = &plan.remove_cloudflared_tunnel
        && tunnel_of(&line).0.as_deref() != Some(want.to_ascii_lowercase().as_str())
    {
        report
            .actions
            .push("cloudflared service kept: it runs another tunnel".into());
        return Ok(());
    }
    let first = match sm.cloudflared_path() {
        Some(cf) => sm.uninstall_cloudflared_service(&cf),
        None => Err("cloudflared was not found".to_owned()),
    };
    if let Err(first) = first {
        sm.delete_cloudflared_service()
            .map_err(|e| format!("The cloudflared service could not be removed: {first}; {e}"))?;
    }
    report.actions.push("cloudflared service removed".into());
    // Revision 16b: its event-log source goes with it.
    if sm.delete_cloudflared_event_log()? {
        report
            .actions
            .push("cloudflared event-log entry removed".into());
    }
    Ok(())
}

/// The plan and report files of the running helper stay (the desktop deletes them).
const HELPER_FILES: [&str; 2] = ["setup-plan.json", "setup-report.json"];

/// Empty the capture server's data folder (Start over, revision 17). Only a folder
/// that is the capture server's (named `capture-server`, or holding its
/// `server.toml`) is emptied; a missing one counts as empty.
pub fn clear_data_dir(dir: &Path) -> Result<usize, String> {
    if !dir.exists() {
        return Ok(0);
    }
    let named = dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("capture-server"));
    if !named && !dir.join("server.toml").is_file() {
        return Err(format!(
            "{} does not look like the capture server's data folder; it was not emptied",
            dir.display()
        ));
    }
    let mut n = 0;
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if HELPER_FILES.iter().any(|h| name.to_str() == Some(*h)) {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let done = if kind.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        done.map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
        n += 1;
    }
    Ok(n)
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

/// One of this computer's IPv4 addresses on a home or office network, with its
/// network adapter (Wi-Fi setup's address list, mobile-capture.md revision 10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAddress {
    pub address: String,
    /// The adapter's name, e.g. `Wi-Fi` or `Ethernet` (`wlan0` on Linux).
    #[serde(default)]
    pub adapter: String,
    /// The adapter's MAC address (for a DHCP reservation).
    #[serde(default)]
    pub mac: String,
    /// Windows network profile: `Public`, `Private` or `DomainAuthenticated`.
    #[serde(default)]
    pub profile: String,
    /// The address came from DHCP (a reservation keeps it fixed).
    #[serde(default)]
    pub dhcp: bool,
}

/// The PowerShell script listing IPv4 addresses with adapter, MAC address and
/// network profile as JSON (Windows; `Get-NetIPAddress`, `Get-NetAdapter`,
/// `Get-NetConnectionProfile`).
pub const ADDRESSES_SCRIPT: &str = "ConvertTo-Json -Compress -InputObject @(Get-NetIPAddress -AddressFamily IPv4 | \
     ForEach-Object { $a = Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; \
     $p = Get-NetConnectionProfile -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; \
     [pscustomobject]@{ address = $_.IPAddress; adapter = $_.InterfaceAlias; mac = [string]$a.MacAddress; \
     profile = [string]$p.NetworkCategory; dhcp = ([string]$_.PrefixOrigin -eq 'Dhcp') } })";

fn usable(ip: &str) -> bool {
    ip.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|a| a.is_private() || a.is_link_local())
}

/// Parse the Windows script's JSON.
pub fn parse_windows_addresses(json: &str) -> Vec<LocalAddress> {
    serde_json::from_str::<Vec<LocalAddress>>(json.trim())
        .unwrap_or_default()
        .into_iter()
        .filter(|a| usable(&a.address))
        .map(|mut a| {
            a.mac = a.mac.replace('-', ":").to_ascii_lowercase();
            a
        })
        .collect()
}

/// Parse `ip -o -4 addr show` (Linux); `mac` reads an adapter's MAC address.
pub fn parse_ip_addr(text: &str, mac: impl Fn(&str) -> String) -> Vec<LocalAddress> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let adapter = f.get(1)?.trim_end_matches(':').to_owned();
            let pos = f.iter().position(|w| *w == "inet")?;
            let address = f.get(pos + 1)?.split('/').next()?.to_owned();
            usable(&address).then(|| LocalAddress {
                mac: mac(&adapter),
                dhcp: f.contains(&"dynamic"),
                address,
                adapter,
                profile: String::new(),
            })
        })
        .collect()
}

/// Parse `ifconfig` (macOS).
pub fn parse_ifconfig(text: &str) -> Vec<LocalAddress> {
    let mut out = Vec::new();
    let mut adapter = String::new();
    let mut mac = String::new();
    let mut found: Vec<String> = Vec::new();
    let flush = |adapter: &str, mac: &str, found: &mut Vec<String>, out: &mut Vec<LocalAddress>| {
        for a in found.drain(..) {
            out.push(LocalAddress {
                address: a,
                adapter: adapter.to_owned(),
                mac: mac.to_owned(),
                profile: String::new(),
                dhcp: false,
            });
        }
    };
    for line in text.lines() {
        if !line.starts_with(['\t', ' ']) && line.contains(':') {
            flush(&adapter, &mac, &mut found, &mut out);
            adapter = line.split(':').next().unwrap_or("").to_owned();
            mac.clear();
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        match (f.first(), f.get(1)) {
            (Some(&"ether"), Some(m)) => mac = (*m).to_owned(),
            (Some(&"inet"), Some(a)) if usable(a) => found.push((*a).to_owned()),
            _ => {}
        }
    }
    flush(&adapter, &mac, &mut found, &mut out);
    out
}

/// This computer's addresses on home or office networks.
pub fn local_addresses() -> Vec<LocalAddress> {
    let found = if cfg!(windows) {
        windows::addresses().unwrap_or_default()
    } else if cfg!(target_os = "macos") {
        run(Path::new("ifconfig"), &[])
            .map(|t| parse_ifconfig(&t))
            .unwrap_or_default()
    } else {
        run(Path::new("ip"), &["-o", "-4", "addr", "show"])
            .map(|t| {
                parse_ip_addr(&t, |a| {
                    std::fs::read_to_string(format!("/sys/class/net/{a}/address"))
                        .map(|m| m.trim().to_owned())
                        .unwrap_or_default()
                })
            })
            .unwrap_or_default()
    };
    if found.is_empty() {
        return lan_addresses()
            .into_iter()
            .map(|address| LocalAddress {
                address,
                ..LocalAddress::default()
            })
            .collect();
    }
    found
}

/// The tunnel a `cloudflared` service runs and its account, from the service's
/// command line (a Windows service's command, a systemd unit or a launchd plist):
/// the `--token` value, which is base64 of a JSON object whose `t` is the tunnel id
/// and `a` the account id (the token that "Get a Cloudflare Tunnel token",
/// `GET /accounts/{account_id}/cfd_tunnel/{tunnel_id}/token`, returns; the spec's
/// sources: "a tunnel's token identifies its tunnel id"), or else a tunnel id
/// written out (`tunnel run <id>`). Never returns the token or its secret.
pub fn tunnel_of(command_line: &str) -> (Option<String>, Option<String>) {
    use base64::Engine as _;
    let text = command_line
        .replace("<string>", " ")
        .replace("</string>", " ");
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| w.trim_matches(|c| c == '"' || c == '\''))
        .collect();
    let token = words.iter().enumerate().find_map(|(i, w)| {
        if *w == "--token" {
            words.get(i + 1).copied()
        } else {
            w.strip_prefix("--token=")
        }
    });
    if let Some(t) = token {
        let engines = [
            base64::engine::general_purpose::STANDARD,
            base64::engine::general_purpose::STANDARD_NO_PAD,
            base64::engine::general_purpose::URL_SAFE,
            base64::engine::general_purpose::URL_SAFE_NO_PAD,
        ];
        let json = engines
            .iter()
            .find_map(|e| e.decode(t.as_bytes()).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        if let Some(v) = json {
            let field = |k: &str| {
                v.get(k)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .filter(|s| !s.is_empty())
            };
            if let Some(id) = field("t").filter(|t| is_uuid(t)) {
                return (Some(id.to_ascii_lowercase()), field("a"));
            }
        }
    }
    let id = words
        .iter()
        .find(|w| is_uuid(w))
        .map(|w| w.to_ascii_lowercase());
    (id, None)
}

/// `8-4-4-4-12` hexadecimal digits.
fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// `services status` with these service controls (`old`: the controls of the
/// service from before the rename).
pub fn status(sm: &dyn ServiceManager, old: Option<&dyn ServiceManager>) -> Status {
    let (cloudflared_tunnel, cloudflared_account) = sm
        .cloudflared_service()
        .map(|(_, line)| tunnel_of(&line))
        .unwrap_or_default();
    Status {
        cloudflared_tunnel,
        cloudflared_account,
        old_name: old.is_some_and(|o| o.server_state() != State::NotInstalled),
        program_version: crate::VERSION.to_owned(),
        program_has_app: crate::PhoneApp::embedded().is_some(),
        program_capture_version: crate::CAPTURE_VERSION.to_owned(),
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
        let url = format!("http://{}{}", config.listen, mk_capture_api::HEALTH_PATH);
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

/// The real service controls of this operating system (every branch compiles on
/// every system).
pub fn system() -> Box<dyn ServiceManager> {
    if cfg!(windows) {
        Box::new(windows::WindowsServices::CURRENT)
    } else if cfg!(target_os = "linux") {
        Box::new(linux::SystemdUser::CURRENT)
    } else if cfg!(target_os = "macos") {
        Box::new(macos::Launchd::CURRENT)
    } else {
        Box::new(Unsupported)
    }
}

/// The controls of the server's service under its name from before the rename
/// (branding.md step 6).
pub fn legacy_system() -> Box<dyn ServiceManager> {
    if cfg!(windows) {
        Box::new(windows::WindowsServices::LEGACY)
    } else if cfg!(target_os = "linux") {
        Box::new(linux::SystemdUser::LEGACY)
    } else if cfg!(target_os = "macos") {
        Box::new(macos::Launchd::LEGACY)
    } else {
        Box::new(Unsupported)
    }
}

/// The real signature check: Authenticode on Windows; elsewhere nothing is
/// downloaded, so every file is refused.
pub fn signature_checker() -> Box<dyn SignatureChecker> {
    if cfg!(windows) {
        Box::new(windows::Authenticode)
    } else {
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

/// Systems without a supported service manager. Like the other systems' managers it
/// compiles everywhere, so every one is type-checked on every build.
#[derive(Debug, Clone, Copy)]
pub struct Unsupported;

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

// Compiled on every system (only `system()` picks by OS), so a missing trait method
// or type error fails every build, not just the matching system's.
pub mod linux {
    //! A systemd user unit (starts at login; at boot once lingering is enabled) and
    //! the `cloudflared` system service installed through `pkexec`.

    use super::*;

    fn unit_path(unit: &str) -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("systemd/user").join(unit))
    }

    fn systemctl(args: &[&str]) -> Result<String, String> {
        run(Path::new("systemctl"), args)
    }

    fn quote(s: &str) -> String {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }

    /// The server's user unit (by name: the current one, or the one from before the
    /// rename).
    #[derive(Debug, Clone, Copy)]
    pub struct SystemdUser {
        pub unit: &'static str,
    }

    impl SystemdUser {
        pub const CURRENT: Self = Self { unit: SERVER_UNIT };
        pub const LEGACY: Self = Self {
            unit: legacy::CAPTURE_UNIT,
        };
    }

    impl ServiceManager for SystemdUser {
        fn server_state(&self) -> State {
            let unit = self.unit;
            match systemctl(&["--user", "is-active", unit]) {
                Ok(s) if s.trim() == "active" => State::Running,
                _ if unit_path(unit).is_some_and(|p| p.is_file()) => State::Stopped,
                _ => State::NotInstalled,
            }
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            let unit_name = self.unit;
            let path = unit_path(unit_name).ok_or("HOME is not set")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let cmd: Vec<String> = std::iter::once(exe.display().to_string())
                .chain(args.iter().cloned())
                .map(|a| quote(&a))
                .collect();
            let unit = format!(
                "[Unit]\nDescription={SERVER_DISPLAY}\nAfter=network-online.target\n\n\
                 [Service]\nExecStart={}\nRestart=on-failure\n\n[Install]\nWantedBy=default.target\n",
                cmd.join(" ")
            );
            std::fs::write(&path, unit).map_err(|e| e.to_string())?;
            systemctl(&["--user", "daemon-reload"])?;
            systemctl(&["--user", "enable", unit_name])?;
            systemctl(&["--user", "restart", unit_name])?;
            // Start at boot rather than at login (allowed for the user by default on
            // most systems; harmless when refused).
            let _ = run(Path::new("loginctl"), &["enable-linger"]);
            Ok(())
        }
        fn uninstall_server(&self) -> Result<(), String> {
            let _ = systemctl(&["--user", "disable", "--now", self.unit]);
            if let Some(p) = unit_path(self.unit) {
                let _ = std::fs::remove_file(p);
            }
            systemctl(&["--user", "daemon-reload"]).map(|_| ())
        }
        fn start_server(&self) -> Result<(), String> {
            systemctl(&["--user", "start", self.unit]).map(|_| ())
        }
        fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
            // `systemctl stop` waits for the process (and ends it after systemd's
            // own stop timeout).
            if self.server_state() == State::Running {
                systemctl(&["--user", "stop", self.unit])?;
            }
            Ok(())
        }
        fn server_path(&self) -> Option<PathBuf> {
            let unit = std::fs::read_to_string(unit_path(self.unit)?).ok()?;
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

pub mod macos {
    //! A launchd agent for the server; `cloudflared service install` with
    //! administrator rights through `osascript`.

    use super::*;

    const CF_PLIST: &str = "/Library/LaunchDaemons/com.cloudflare.cloudflared.plist";

    fn plist_path(label: &str) -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library/LaunchAgents")
                .join(format!("{label}.plist"))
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

    /// The server's launchd agent (by label: the current one, or the one from
    /// before the rename).
    #[derive(Debug, Clone, Copy)]
    pub struct Launchd {
        pub label: &'static str,
    }

    impl Launchd {
        pub const CURRENT: Self = Self {
            label: SERVER_LABEL,
        };
        pub const LEGACY: Self = Self {
            label: legacy::CAPTURE_LABEL,
        };
    }

    impl ServiceManager for Launchd {
        fn server_state(&self) -> State {
            match run(Path::new("launchctl"), &["list", self.label]) {
                Ok(out) if out.contains("\"PID\"") => State::Running,
                Ok(_) => State::Stopped,
                Err(_) if plist_path(self.label).is_some_and(|p| p.is_file()) => State::Stopped,
                Err(_) => State::NotInstalled,
            }
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            let label = self.label;
            let path = plist_path(label).ok_or("HOME is not set")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let items: String = std::iter::once(exe.display().to_string())
                .chain(args.iter().cloned())
                .map(|a| format!("    <string>{}</string>\n", xml(&a)))
                .collect();
            let plist = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{label}</string>\n  <key>ProgramArguments</key>\n  <array>\n{items}  </array>\n\
                 <key>RunAtLoad</key><true/>\n  <key>KeepAlive</key><true/>\n</dict>\n</plist>\n"
            );
            std::fs::write(&path, plist).map_err(|e| e.to_string())?;
            let p = path.display().to_string();
            let _ = run(Path::new("launchctl"), &["unload", &p]);
            run(Path::new("launchctl"), &["load", "-w", &p]).map(|_| ())
        }
        fn uninstall_server(&self) -> Result<(), String> {
            if let Some(path) = plist_path(self.label) {
                let p = path.display().to_string();
                let _ = run(Path::new("launchctl"), &["unload", "-w", &p]);
                let _ = std::fs::remove_file(path);
            }
            Ok(())
        }
        fn start_server(&self) -> Result<(), String> {
            run(Path::new("launchctl"), &["start", self.label]).map(|_| ())
        }
        fn stop_server(&self, _: std::time::Duration) -> Result<(), String> {
            // Unloading stops it (KeepAlive would restart a plain stop).
            if let Some(path) = plist_path(self.label).filter(|p| p.is_file()) {
                let p = path.display().to_string();
                let _ = run(Path::new("launchctl"), &["unload", &p]);
            }
            Ok(())
        }
        fn server_path(&self) -> Option<PathBuf> {
            let text = std::fs::read_to_string(plist_path(self.label)?).ok()?;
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

pub mod windows {
    //! Windows: the server as a Windows service, `cloudflared` through its own
    //! `service install`, and the installer's Authenticode signature checked by
    //! Windows through PowerShell's `Get-AuthenticodeSignature` (no unsafe code: the
    //! workspace forbids it).
    //!
    //! The service logic here compiles on every operating system, so a missing trait
    //! method or a type error fails the Linux CI too. Only the calls into Windows sit
    //! in the small [`Os`] shim: the real one (`cfg(windows)`, the `windows-service`
    //! crate's Service Control Manager API) and a stand-in elsewhere that answers
    //! "Windows only". The real shim cannot be compiled outside Windows.

    use std::time::Duration;

    use super::*;

    const CLOUDFLARED_SERVICE: &str = "Cloudflared";
    const DESCRIPTION: &str =
        "Keeps receipts and expenses sent from your phone until MoneyKeep collects them.";

    /// A service as the Service Control Manager reports it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Queried {
        /// `Stopped`, or `Running` for every other state (starting, stopping, …).
        pub state: State,
        /// The registered command line (program and arguments).
        pub command: String,
        pub pid: Option<u32>,
    }

    /// The calls into Windows. Every signature is checked on every system through
    /// the stand-in implementation.
    pub trait WindowsApi {
        fn query(name: &str) -> Option<Queried>;
        /// Create the service, or change an existing one's configuration, then start
        /// it.
        fn install(
            name: &str,
            display: &str,
            description: &str,
            exe: &Path,
            args: &[String],
        ) -> Result<(), String>;
        /// Ask the service to stop (no wait).
        fn stop(name: &str) -> Result<(), String>;
        fn start(name: &str) -> Result<(), String>;
        fn delete(name: &str) -> Result<(), String>;
        /// Run a program without a console window; its output.
        fn run_hidden(program: &Path, args: &[&str]) -> Result<std::process::Output, String>;
        /// `service-run`: hand control to the Service Control Manager.
        fn run_service(data: PathBuf, allow_lan: bool) -> Result<(), String>;
    }

    #[cfg(windows)]
    pub use real::Real as Os;
    #[cfg(not(windows))]
    pub use stand_in::StandIn as Os;

    fn hidden(program: &Path, args: &[&str]) -> Result<(), String> {
        let out = Os::run_hidden(program, args)?;
        if out.status.success() {
            Ok(())
        } else {
            // cloudflared writes some errors to standard output (revision 16b).
            let err = String::from_utf8_lossy(&out.stderr);
            let text = if err.trim().is_empty() {
                String::from_utf8_lossy(&out.stdout).into_owned()
            } else {
                err.into_owned()
            };
            Err(format!("{} failed: {}", program.display(), text.trim()))
        }
    }

    /// The server's Windows service (by name: the current one, or the one from
    /// before the rename).
    #[derive(Debug, Clone, Copy)]
    pub struct WindowsServices {
        pub name: &'static str,
    }

    impl WindowsServices {
        pub const CURRENT: Self = Self {
            name: SERVER_SERVICE,
        };
        pub const LEGACY: Self = Self {
            name: legacy::CAPTURE_SERVICE,
        };
    }

    impl ServiceManager for WindowsServices {
        fn server_state(&self) -> State {
            Os::query(self.name).map_or(State::NotInstalled, |q| q.state)
        }
        fn install_server(&self, exe: &Path, args: &[String]) -> Result<(), String> {
            // Only the current name is ever installed; the old name is only
            // stopped, started again after a failed move, and removed.
            if self.name != SERVER_SERVICE {
                return Err("the service with the old name is not installed again".into());
            }
            Os::install(SERVER_SERVICE, SERVER_DISPLAY, DESCRIPTION, exe, args)
        }
        fn uninstall_server(&self) -> Result<(), String> {
            if Os::query(self.name).is_none() {
                return Ok(());
            }
            self.stop_server(Duration::from_secs(30))?;
            Os::delete(self.name)
        }
        fn start_server(&self) -> Result<(), String> {
            Os::start(self.name)
        }
        fn stop_server(&self, wait: Duration) -> Result<(), String> {
            let Some(first) = Os::query(self.name) else {
                return Ok(());
            };
            if first.state == State::Stopped {
                return Ok(());
            }
            // A service already stopping refuses a second stop; the wait follows.
            let _ = Os::stop(self.name);
            let started = std::time::Instant::now();
            while started.elapsed() < wait {
                match Os::query(self.name) {
                    Some(q) if q.state == State::Stopped => return Ok(()),
                    None => return Ok(()),
                    _ => std::thread::sleep(Duration::from_millis(500)),
                }
            }
            // Still running after the wait: end its process.
            let pid = Os::query(self.name)
                .and_then(|q| q.pid)
                .or(first.pid)
                .ok_or("the capture server did not stop and its process is unknown")?;
            hidden(Path::new("taskkill"), &["/F", "/PID", &pid.to_string()])
        }
        fn server_path(&self) -> Option<PathBuf> {
            Os::query(self.name).and_then(|q| program_of(&q.command))
        }
        fn cloudflared_path(&self) -> Option<PathBuf> {
            let extra: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles"]
                .iter()
                .filter_map(std::env::var_os)
                .map(|p| PathBuf::from(p).join("cloudflared"))
                .collect();
            find_program("cloudflared", &extra)
        }
        fn cloudflared_service(&self) -> Option<(State, String)> {
            Os::query(CLOUDFLARED_SERVICE).map(|q| (q.state, q.command))
        }
        fn install_cloudflared_package(&self, installer: &Path) -> Result<(), String> {
            let file = installer.display().to_string();
            hidden(Path::new("msiexec"), &["/i", &file, "/quiet", "/norestart"])
        }
        fn install_cloudflared_service(&self, exe: &Path, token: &str) -> Result<(), String> {
            hidden(exe, &["service", "install", token])
        }
        fn uninstall_cloudflared_service(&self, exe: &Path) -> Result<(), String> {
            hidden(exe, &["service", "uninstall"])
        }
        fn delete_cloudflared_service(&self) -> Result<(), String> {
            // A stopped service makes `stop` fail; `delete` decides.
            let _ = hidden(Path::new("sc.exe"), &["stop", CLOUDFLARED_SERVICE]);
            hidden(Path::new("sc.exe"), &["delete", CLOUDFLARED_SERVICE])
        }
        fn delete_cloudflared_event_log(&self) -> Result<bool, String> {
            // `reg query` fails when the key is not there: nothing to delete.
            let reg = Path::new("reg.exe");
            if hidden(reg, &["query", CLOUDFLARED_EVENT_LOG_KEY]).is_err() {
                return Ok(false);
            }
            hidden(reg, &["delete", CLOUDFLARED_EVENT_LOG_KEY, "/f"]).map(|()| true)
        }
        fn add_firewall_rule(&self, rule: &FirewallRule) -> Result<bool, String> {
            let script = firewall_script(rule)?;
            hidden(
                Path::new("powershell"),
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            )
            .map(|()| true)
        }
        fn remove_firewall_rule(&self, name: &str) -> Result<bool, String> {
            let script = firewall_remove_script(name);
            hidden(
                Path::new("powershell"),
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            )
            .map(|()| true)
        }
        fn firewall_scan(
            &self,
            rule_name: &str,
            program: &str,
        ) -> Result<Option<FirewallScan>, String> {
            let out = powershell_output(&firewall_scan_script(rule_name, program))?;
            parse_firewall_scan(&out).map(Some)
        }
        fn network_profiles(&self) -> Result<Vec<NetProfile>, String> {
            parse_network_profiles(&powershell_output(NETWORK_PROFILES_SCRIPT)?)
        }
        fn remove_firewall_rule_id(&self, id: &str) -> Result<(), String> {
            hidden(
                Path::new("powershell"),
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    &firewall_remove_id_script(id),
                ],
            )
        }
    }

    /// A PowerShell script's standard output.
    fn powershell_output(script: &str) -> Result<String, String> {
        let out = Os::run_hidden(
            Path::new("powershell"),
            &["-NoProfile", "-NonInteractive", "-Command", script],
        )?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(format!(
                "powershell failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    /// The PowerShell script that reports a file's Authenticode signer only when the
    /// signature is `Valid` (exit code 2 and the status otherwise).
    pub fn authenticode_script(file: &Path) -> String {
        let path = file.display().to_string().replace('\'', "''");
        format!(
            "$s = Get-AuthenticodeSignature -LiteralPath '{path}'; \
             if ($s.Status -ne 'Valid') {{ Write-Output $s.Status; exit 2 }}; \
             Write-Output $s.SignerCertificate.Subject"
        )
    }

    /// Authenticode through Windows (`Get-AuthenticodeSignature`): `Ok` with the
    /// signer's subject only when the status is `Valid`.
    #[derive(Debug, Clone, Copy)]
    pub struct Authenticode;

    impl SignatureChecker for Authenticode {
        fn signer(&self, file: &Path) -> Result<String, String> {
            let script = authenticode_script(file);
            let out = Os::run_hidden(
                Path::new("powershell"),
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            )?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if out.status.success() {
                Ok(text)
            } else {
                Err(format!("signature status {text}"))
            }
        }
    }

    /// The IPv4 addresses with adapter, MAC address and network profile (as the user;
    /// no elevation needed).
    pub fn addresses() -> Result<Vec<LocalAddress>, String> {
        let out = Os::run_hidden(
            Path::new("powershell"),
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                ADDRESSES_SCRIPT,
            ],
        )?;
        Ok(parse_windows_addresses(&String::from_utf8_lossy(
            &out.stdout,
        )))
    }

    /// `service-run`.
    pub fn run_service(data: PathBuf, allow_lan: bool) -> Result<(), String> {
        Os::run_service(data, allow_lan)
    }

    /// Start the capture server as the service: log to `server.log`, inbox key in
    /// its file. Shared by the real shim's service main.
    pub fn start_for_service(data: &Path, allow_lan: bool) -> Result<crate::Running, String> {
        crate::Options::for_dir(data, allow_lan).and_then(|mut o| {
            o.key_home = crate::KeyHome::File;
            o.log = crate::file_log(&data.join("server.log"));
            crate::start(o)
        })
    }

    #[cfg(not(windows))]
    mod stand_in {
        //! Outside Windows: every call answers "Windows only" (the service logic
        //! above still compiles and is type-checked here).
        use super::*;

        const WINDOWS_ONLY: &str = "Windows only";

        #[derive(Debug)]
        pub struct StandIn;

        impl WindowsApi for StandIn {
            fn query(_: &str) -> Option<Queried> {
                None
            }
            fn install(_: &str, _: &str, _: &str, _: &Path, _: &[String]) -> Result<(), String> {
                Err(WINDOWS_ONLY.into())
            }
            fn stop(_: &str) -> Result<(), String> {
                Err(WINDOWS_ONLY.into())
            }
            fn start(_: &str) -> Result<(), String> {
                Err(WINDOWS_ONLY.into())
            }
            fn delete(_: &str) -> Result<(), String> {
                Err(WINDOWS_ONLY.into())
            }
            fn run_hidden(_: &Path, _: &[&str]) -> Result<std::process::Output, String> {
                Err(WINDOWS_ONLY.into())
            }
            fn run_service(_: PathBuf, _: bool) -> Result<(), String> {
                Err(WINDOWS_ONLY.into())
            }
        }
    }

    #[cfg(windows)]
    mod real {
        //! The Service Control Manager through the `windows-service` crate (0.8),
        //! and processes without a console window. Compiled on Windows only.
        use std::ffi::OsString;
        use std::os::windows::process::CommandExt;
        use std::sync::OnceLock;
        use std::sync::mpsc;
        use std::time::Duration;

        use windows_service::service::{
            ServiceAccess, ServiceControl, ServiceControlAccept, ServiceErrorControl,
            ServiceExitCode, ServiceInfo, ServiceStartType, ServiceState, ServiceStatus,
            ServiceType,
        };
        use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
        use windows_service::service_manager::{ServiceManager as Scm, ServiceManagerAccess};
        use windows_service::{define_windows_service, service_dispatcher};

        use super::*;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        fn err(e: windows_service::Error) -> String {
            e.to_string()
        }

        fn scm(access: ServiceManagerAccess) -> Result<Scm, String> {
            Scm::local_computer(None::<&str>, access).map_err(err)
        }

        #[derive(Debug)]
        pub struct Real;

        impl WindowsApi for Real {
            fn query(name: &str) -> Option<Queried> {
                let svc = scm(ServiceManagerAccess::CONNECT)
                    .ok()?
                    .open_service(
                        name,
                        ServiceAccess::QUERY_STATUS | ServiceAccess::QUERY_CONFIG,
                    )
                    .ok()?;
                let status = svc.query_status().ok()?;
                let state = match status.current_state {
                    ServiceState::Stopped => State::Stopped,
                    _ => State::Running,
                };
                let command = svc
                    .query_config()
                    .map(|c| c.executable_path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                Some(Queried {
                    state,
                    command,
                    pid: status.process_id,
                })
            }

            fn install(
                name: &str,
                display: &str,
                description: &str,
                exe: &Path,
                args: &[String],
            ) -> Result<(), String> {
                let manager =
                    scm(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
                let info = ServiceInfo {
                    name: OsString::from(name),
                    display_name: OsString::from(display),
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
                let svc = match manager.open_service(name, access) {
                    Ok(svc) => {
                        svc.change_config(&info).map_err(err)?;
                        svc
                    }
                    Err(_) => manager.create_service(&info, access).map_err(err)?,
                };
                let _ = svc.set_description(description);
                let running = svc
                    .query_status()
                    .is_ok_and(|s| s.current_state != ServiceState::Stopped);
                if running {
                    return Ok(());
                }
                svc.start::<&str>(&[]).map_err(err)
            }

            fn stop(name: &str) -> Result<(), String> {
                let svc = scm(ServiceManagerAccess::CONNECT)?
                    .open_service(name, ServiceAccess::STOP)
                    .map_err(err)?;
                svc.stop().map(|_| ()).map_err(err)
            }

            fn start(name: &str) -> Result<(), String> {
                let svc = scm(ServiceManagerAccess::CONNECT)?
                    .open_service(name, ServiceAccess::START)
                    .map_err(err)?;
                svc.start::<&str>(&[]).map_err(err)
            }

            fn delete(name: &str) -> Result<(), String> {
                let svc = scm(ServiceManagerAccess::CONNECT)?
                    .open_service(name, ServiceAccess::DELETE)
                    .map_err(err)?;
                svc.delete().map_err(err)
            }

            fn run_hidden(program: &Path, args: &[&str]) -> Result<std::process::Output, String> {
                std::process::Command::new(program)
                    .args(args)
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(|e| format!("cannot run {}: {e}", program.display()))
            }

            fn run_service(data: PathBuf, allow_lan: bool) -> Result<(), String> {
                let _ = ARGS.set((data, allow_lan));
                service_dispatcher::start(SERVER_SERVICE, ffi_service_main).map_err(err)
            }
        }

        static ARGS: OnceLock<(PathBuf, bool)> = OnceLock::new();

        define_windows_service!(ffi_service_main, service_main);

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
            let status =
                |state: ServiceState, accept: ServiceControlAccept, code: u32| ServiceStatus {
                    service_type: ServiceType::OWN_PROCESS,
                    current_state: state,
                    controls_accepted: accept,
                    exit_code: ServiceExitCode::Win32(code),
                    checkpoint: 0,
                    wait_hint: Duration::default(),
                    process_id: None,
                };
            let (data, allow_lan) = ARGS.get().cloned().ok_or("no service arguments")?;
            match start_for_service(&data, allow_lan) {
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
                    crate::file_log(&data.join("server.log"))(&format!("could not start: {e}"));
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

    #[cfg(test)]
    mod tests {
        #![allow(clippy::unwrap_used)]
        use super::*;

        /// Outside Windows the service logic is compiled and answers safely: no
        /// service, and every action says "Windows only".
        #[cfg(not(windows))]
        #[test]
        fn stand_in_answers_windows_only() {
            let w = WindowsServices::CURRENT;
            assert_eq!(w.server_state(), State::NotInstalled);
            let old = WindowsServices::LEGACY;
            assert_eq!(old.server_state(), State::NotInstalled);
            assert!(old.install_server(Path::new("x"), &[]).is_err());
            assert!(old.uninstall_server().is_ok(), "nothing to remove");
            assert!(w.server_path().is_none());
            assert!(
                w.stop_server(Duration::from_millis(1)).is_ok(),
                "nothing to stop"
            );
            assert_eq!(w.start_server().unwrap_err(), "Windows only");
            assert_eq!(
                w.install_server(Path::new("x"), &[]).unwrap_err(),
                "Windows only"
            );
            assert!(w.cloudflared_service().is_none());
            assert_eq!(
                Authenticode.signer(Path::new("x")).unwrap_err(),
                "Windows only"
            );
            assert_eq!(
                run_service(PathBuf::from("x"), false).unwrap_err(),
                "Windows only"
            );
        }

        #[test]
        fn authenticode_script_quotes_the_path() {
            let s = authenticode_script(Path::new("C:\\Users\\O'Neil\\x.msi"));
            assert!(
                s.contains("-LiteralPath 'C:\\Users\\O''Neil\\x.msi'"),
                "{s}"
            );
            assert!(s.contains("if ($s.Status -ne 'Valid')"));
        }
    }
}
